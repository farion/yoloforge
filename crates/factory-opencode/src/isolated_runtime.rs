//! Native OpenCode server with repo-bounded configuration discovery.
//! The pinned CLI also provides the Bun runtime; no user Node/Bun installation
//! or user package/config directory is used.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

const FILES: &[(&str, &[u8])] = &[
    ("package.json", include_bytes!("../runtime/package.json")),
    ("bun.lock", include_bytes!("../runtime/bun.lock")),
    ("server.js", include_bytes!("../runtime/server.js")),
    (
        "model-startup.js",
        include_bytes!("../runtime/model-startup.js"),
    ),
    (
        "mcp-elicitation.js",
        include_bytes!("../runtime/mcp-elicitation.js"),
    ),
    ("continuity.js", include_bytes!("../runtime/continuity.js")),
    (
        "conversation-order.js",
        include_bytes!("../runtime/conversation-order.js"),
    ),
    (
        "plugin-runtime.js",
        include_bytes!("../runtime/plugin-runtime.js"),
    ),
    (
        "statistics-capture.js",
        include_bytes!("../runtime/statistics-capture.js"),
    ),
    (
        "statistics-runtime.js",
        include_bytes!("../runtime/statistics-runtime.js"),
    ),
    (
        "event-publication.js",
        include_bytes!("../runtime/event-publication.js"),
    ),
    ("scope.js", include_bytes!("../runtime/scope.js")),
    (
        "native-runtime.js",
        include_bytes!("../runtime/native-runtime.js"),
    ),
    (
        "native-models.js",
        include_bytes!("../runtime/native-models.js"),
    ),
    (
        "native-auth.js",
        include_bytes!("../runtime/native-auth.js"),
    ),
    (
        "native-scope.js",
        include_bytes!("../runtime/native-scope.js"),
    ),
    (
        "native-catalog.js",
        include_bytes!("../runtime/native-catalog.js"),
    ),
    ("bunfig.toml", include_bytes!("../runtime/bunfig.toml")),
    ("tsconfig.json", include_bytes!("../runtime/tsconfig.json")),
    // Override target for the Claude Agent SDK's bundled `claude`; OpenCode runs `claude` from PATH.
    (
        "no-claude-binary/package.json",
        include_bytes!("../runtime/no-claude-binary/package.json"),
    ),
];

#[derive(Clone, Copy)]
pub enum Scope {
    Central,
    Repository,
}

/// Explicit Factory-owned configuration, independent of repository discovery.
/// Must match locationConfigFile in runtime/scope.js.
pub fn location_config_file(config_directory: &Path, workspace: &Path) -> Result<PathBuf> {
    let workspace = workspace.canonicalize()?;
    let directory = workspace
        .to_str()
        .context("OpenCode workspace is not UTF-8")?;
    let directory = if cfg!(windows) {
        let directory = directory
            .strip_prefix(r"\\?\UNC\")
            .map(|s| format!("//{s}"))
            .unwrap_or_else(|| {
                directory
                    .strip_prefix(r"\\?\")
                    .unwrap_or(directory)
                    .to_owned()
            });
        let mut directory = directory.replace('\\', "/");
        if directory.as_bytes().get(1) == Some(&b':') {
            directory[..1].make_ascii_lowercase();
        }
        directory
    } else {
        directory.to_owned()
    };
    Ok(config_directory
        .join("locations")
        .join(format!("{:x}.json", Sha256::digest(directory.as_bytes()))))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/isolated_runtime/support/factory_location_configuration_is_private_canonical_and_workspace_specific.rs"));

pub fn server_command(
    mut command: tokio::process::Command,
    script: &Path,
    scope: Scope,
    port: u16,
) -> tokio::process::Command {
    command
        .env("BUN_BE_BUN", "1")
        .args(server_arguments(script, scope, port));
    command
}

pub fn server_arguments(script: &Path, scope: Scope, port: u16) -> Vec<OsString> {
    let directory = script
        .parent()
        .expect("isolated server has a runtime directory");
    let mut arguments = runtime_options(directory);
    arguments.extend([
        script.as_os_str().to_owned(),
        match scope {
            Scope::Central => "central",
            Scope::Repository => "repo",
        }
        .into(),
        port.to_string().into(),
    ]);
    arguments
}

fn runtime_options(directory: &Path) -> Vec<OsString> {
    vec![
        "--no-env-file".into(),
        "--no-install".into(),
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
    ensure!(
        directory.is_absolute(),
        "OpenCode runtime directory must be absolute"
    );
    let directory = directory.canonicalize()?;
    for (name, bytes) in FILES {
        let file = directory.join(name);
        ensure!(
            fs::symlink_metadata(&file)?.file_type().is_file() && fs::read(&file)? == *bytes,
            "Preinstalled OpenCode runtime does not match this Factory build: {name}"
        );
    }
    ensure!(
        directory.join("node_modules/@opencode/server").is_dir(),
        "Preinstalled OpenCode server modules are missing"
    );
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
    let parent = path
        .parent()
        .context("Missing OpenCode runtime directory")?;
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
            || fs::read(&path).ok().as_deref() != Some(*bytes)
        {
            write_private(&path, bytes)?;
        }
    }
    let ready = directory.join("ready");
    if !ready.is_file()
        || factory_platform::ensure_private(&ready).is_err()
        || !directory.join("node_modules/@opencode/server").is_dir()
    {
        let home = directory.join("home");
        factory_platform::private_dir(&home)?;
        let cache = root.join("module-cache");
        factory_platform::private_dir(&cache)?;
        let command = || {
            let mut command =
                tokio::process::Command::from(factory_platform::background_command(binary));
            command
                .env_clear()
                .env("BUN_BE_BUN", "1")
                .env("HOME", &home)
                .env("USERPROFILE", &home)
                .env("XDG_CONFIG_HOME", home.join("config"))
                .env("XDG_CACHE_HOME", home.join("cache"))
                .env("BUN_INSTALL_CACHE_DIR", &cache)
                .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                .envs(
                    [
                        "HTTP_PROXY",
                        "HTTPS_PROXY",
                        "ALL_PROXY",
                        "NO_PROXY",
                        "http_proxy",
                        "https_proxy",
                        "all_proxy",
                        "no_proxy",
                        "SSL_CERT_FILE",
                        "SSL_CERT_DIR",
                        "NODE_EXTRA_CA_CERTS",
                    ]
                    .into_iter()
                    .filter_map(|key| std::env::var_os(key).map(|value| (key, value))),
                )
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
        let output = tokio::time::timeout(
            Duration::from_secs(180),
            command()
                .arg("--no-env-file")
                .arg(path_option("--config=", &directory.join("bunfig.toml")))
                .args(["install", "--frozen-lockfile", "--ignore-scripts"])
                .output(),
        )
        .await
        .context(
            "Installation der isolierten OpenCode-Servermodule hat das Zeitlimit überschritten",
        )?
        .context("OpenCode-Bun-Runtime konnte nicht gestartet werden")?;
        ensure!(
            output.status.success(),
            "Installation der isolierten OpenCode-Servermodule fehlgeschlagen: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        ensure!(
            directory.join("node_modules/@opencode/server").is_dir(),
            "OpenCode server modules are missing after installation"
        );
        let output = tokio::time::timeout(
            Duration::from_secs(20),
            command()
                .args(runtime_options(&directory))
                .args(["server.js", "--check"])
                .output(),
        )
        .await
        .context("OpenCode server module check timed out")??;
        ensure!(
            output.status.success()
                && String::from_utf8_lossy(&output.stdout)
                    .contains("Native OpenCode modules loaded; no server or database started."),
            "OpenCode server modules could not load: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        write_private(&ready, b"ready")?;
    }
    Ok(directory.join("server.js"))
}

#[cfg(test)]
#[path = "../tests/unit/isolated_runtime/tests.rs"]
mod tests;
