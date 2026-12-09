//! The model gateway's central OpenCode lifecycle belongs to factoryd.
use anyhow::{ensure, Context, Result};
use factory_core::RequestId;
use factory_opencode::distribution::{self, VERSION};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::{Child, Command};

const CONFIG_FILES: &[&str] = &[
    "opencode.json",
    "opencode.jsonc",
    ".opencode.json",
    ".opencode",
];

fn private_dir(path: &Path) -> Result<PathBuf> {
    factory_platform::private_dir(path)?;
    Ok(path.canonicalize()?)
}

fn absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

fn check_workspace_config(workspace: &Path, database: &Path) -> Result<()> {
    for parent in workspace.ancestors() {
        for file in CONFIG_FILES {
            let config = parent.join(file);
            if absent(&config)? {
                continue;
            }
            let fix = if parent.parent().is_some() {
                format!(
                    "Use --database with an absolute path outside {}, \
                     or remove the OpenCode configuration above.",
                    parent.display()
                )
            } else {
                "Remove the OpenCode configuration above.".to_owned()
            };
            anyhow::bail!(
                "Factory did not start. Its OpenCode would pick up settings from:\n  {}\n\n\
                 Factory keeps OpenCode's working folder with its database. OpenCode looks for \
                 settings in that folder and the folders above it. Your database path is:\n  {}\n\n\
                 {}",
                config.display(),
                database.display(),
                fix,
            );
        }
    }
    Ok(())
}

fn secret() -> String {
    format!("{}{}", RequestId::new(), RequestId::new())
}

fn model_key(path: &Path) -> Result<String> {
    if absent(path)? {
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing state directory")?)?;
        factory_platform::private_file(file.path())?;
        writeln!(file, "{}", secret())?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path)?;
        factory_platform::sync_dir(path.parent().expect("validated parent"))?;
    }
    let metadata = fs::symlink_metadata(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= 130,
        "Factory model key must be a private regular file: {}",
        path.display()
    );
    factory_platform::ensure_private(path)?;
    Ok(fs::read_to_string(path)?
        .trim_end_matches(['\n', '\r'])
        .to_owned())
}

pub struct Runtime {
    _lock: File,
    binary: PathBuf,
    workspace: PathBuf,
    environment: Vec<(&'static str, PathBuf)>,
    password: String,
    model_key: String,
    port: u16,
    child: Option<Child>,
    claude_config_dir: Option<PathBuf>,
}

impl Runtime {
    pub async fn start(
        database: &Path,
        binary: Option<&Path>,
        claude_config_dir: Option<&Path>,
    ) -> Result<(Self, factoryd::model_gateway::Gateway)> {
        let name = database
            .file_name()
            .context("Factory database needs a filename")?;
        let mut directory = name.to_os_string();
        directory.push(".opencode");
        let root = private_dir(&database.with_file_name(directory))?;
        let mut options = OpenOptions::new();
        options
            .read(true)
            .write(true)
            .create(true)
            .truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let lock = options.open(root.join("runtime.lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)
            .context("This Factory OpenCode state is already in use")?;
        let workspace = private_dir(&root.join("workspace"))?;
        ensure!(
            absent(Path::new("/etc/opencode"))?,
            "Factory did not start. Its OpenCode would pick up system-wide settings \
             from /etc/opencode.\n\n\
             Remove /etc/opencode or run Factory in a container without it."
        );
        check_workspace_config(&workspace, database)?;
        let environment = [
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
            ("XDG_RUNTIME_DIR", "runtime"),
            ("TMPDIR", "tmp"),
        ]
        .into_iter()
        .map(|(name, dir)| Ok((name, private_dir(&root.join(dir))?)))
        .collect::<Result<Vec<_>>>()?;
        ensure!(claude_config_dir.is_none_or(|dir| dir.is_absolute() && dir.to_str().is_some()),
            "--claude-agent-config-dir must be an absolute UTF-8 path");
        #[cfg(target_os = "macos")]
        if let Some((_, home)) = environment.iter().find(|(name, _)| *name == "HOME") {
            // A broken link only disables Claude Agent, never the Factory's OpenCode.
            if let Err(error) = factory_platform::link_login_keychain(home, claude_config_dir.is_some(),
                std::env::var_os("HOME").map(PathBuf::from).as_deref()) {
                eprintln!("Claude Agent: macOS-Schlüsselbund nicht verfügbar: {error:#}");
            }
        }
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let binary = distribution::binary(&root, binary).await?;
        let mut runtime = Self {
            _lock: lock,
            binary,
            workspace,
            environment,
            password: secret(),
            model_key: String::new(),
            port,
            child: None,
            claude_config_dir: claude_config_dir.map(Path::to_path_buf),
        };
        let version = tokio::time::timeout(
            Duration::from_secs(5),
            runtime.command().arg("--version").output(),
        )
        .await??;
        ensure!(
            version.status.success()
                && std::str::from_utf8(&version.stdout)?.trim() == format!("opencode v{VERSION}"),
            "factoryd requires OpenCode {VERSION}; check its cache or FACTORY_OPENCODE_BIN"
        );
        let key_file = root.join("model.key");
        runtime.model_key=model_key(&key_file)?;
        let gateway = factoryd::model_gateway::Gateway::managed(
            runtime.url(),
            runtime.password.clone(),
            runtime.model_key.clone(),
        )?;
        runtime.spawn().await?;
        println!(
            "Factory-owned OpenCode ready; runner model key file: {}",
            key_file.display()
        );
        Ok((runtime, gateway))
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn execution_client(&self) -> Result<factory_opencode::OpenCodeClient> {
        factory_opencode::OpenCodeClient::from_credentials(self.url(),self.password.clone())
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.binary);
        command
            .env_clear()
            .envs(self.environment.iter().map(|(key, path)| (*key, path)))
            .env("OPENCODE_PASSWORD", &self.password)
            .env("FACTORY_MODEL_KEY", &self.model_key)
            .current_dir(&self.workspace)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.env("PATH", "/usr/local/bin:/usr/bin:/bin");
        // Claude Agent starts the user's installed `claude`, which finds its login through these.
        if let Some(directory) = &self.claude_config_dir {
            command.env("CLAUDE_CONFIG_DIR", directory)
                .envs(["PATH", "USER"].into_iter().filter_map(|key| std::env::var_os(key).map(|value| (key, value))));
        }
        #[cfg(windows)]
        {
            for key in ["SystemRoot", "WINDIR", "COMSPEC", "PATHEXT", "PATH"] {
                if let Some(value) = std::env::var_os(key) {
                    command.env(key, value);
                }
            }
            for (key, source) in [
                ("USERPROFILE", "HOME"), ("APPDATA", "XDG_CONFIG_HOME"),
                ("LOCALAPPDATA", "XDG_DATA_HOME"), ("TEMP", "TMPDIR"), ("TMP", "TMPDIR"),
            ] {
                if let Some((_, path)) = self.environment.iter().find(|(name, _)| *name == source) {
                    command.env(key, path);
                }
            }
        }
        command
    }

    async fn spawn(&mut self) -> Result<()> {
        let mut child = self
            .command()
            .args([
                "serve",
                "--hostname",
                "127.0.0.1",
                "--port",
                &self.port.to_string(),
            ])
            .spawn()
            .context("Could not start Factory-owned OpenCode")?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(400))
            .build()?;
        let endpoint = format!("{}/api/info", self.url());
        let readiness = async {
            loop {
                ensure!(
                    child.try_wait()?.is_none(),
                    "Factory-owned OpenCode exited during startup"
                );
                if let Ok(response) = client
                    .get(&endpoint)
                    .basic_auth("opencode", Some(&self.password))
                    .send()
                    .await
                {
                    if response.status().is_success() {
                        let value: serde_json::Value = response.json().await?;
                        ensure!(
                            value["version"] == VERSION,
                            "Unexpected version of Factory-owned OpenCode"
                        );
                        return Ok(());
                    }
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(15), readiness)
            .await
            .context("Factory-owned OpenCode is not ready")??;
        self.child = Some(child);
        Ok(())
    }

    pub async fn supervise(&mut self) {
        loop {
            if let Some(child) = &mut self.child {
                // Keep the child in self while waiting, so cancelling this future
                // on Factory shutdown does not drop a still-running process early.
                let _ = child.wait().await;
                self.child = None;
                eprintln!("Factory-owned OpenCode exited; restarting");
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
            if let Err(error) = self.spawn().await {
                eprintln!("Factory-owned OpenCode restart failed: {error}");
            }
        }
    }

    pub async fn shutdown(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_external_config_and_how_to_resolve_it() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join(".opencode");
        let database = dir.path().join("data/factory.state");
        let workspace = dir.path().join("data/factory.state.opencode/workspace");
        fs::create_dir(&config).unwrap();
        fs::create_dir_all(&workspace).unwrap();

        let message = check_workspace_config(&workspace, &database)
            .unwrap_err()
            .to_string();
        for path in [&config, &database] {
            assert!(message.contains(path.to_str().unwrap()));
        }
        assert!(message.contains("folders above it"));
        assert!(message.ends_with(&format!(
            "Use --database with an absolute path outside {}, \
             or remove the OpenCode configuration above.",
            dir.path().display()
        )));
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
}
