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

fn private_dir(path: &Path) -> Result<PathBuf> {
    // These are Factory-owned runtime directories. Older OpenCode versions
    // created config/opencode with 0755; repair only the owned directory itself.
    factory_platform::repair_private_dir(path)?;
    Ok(path.canonicalize()?)
}

fn private_environment(root: &Path) -> Result<Vec<(&'static str, PathBuf)>> {
    let mut environment = [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_RUNTIME_DIR", "runtime"),
        ("TMPDIR", "tmp"),
        ("OPENCODE_CONFIG_DIR", "config/opencode"),
    ]
    .into_iter()
    .map(|(name, dir)| Ok((name, private_dir(&root.join(dir))?)))
    .collect::<Result<Vec<_>>>()?;
    // Keep platform aliases inside the same private tree too.
    for (key, source) in [
        ("USERPROFILE", "HOME"), ("APPDATA", "XDG_CONFIG_HOME"),
        ("LOCALAPPDATA", "XDG_DATA_HOME"), ("TEMP", "TMPDIR"), ("TMP", "TMPDIR"),
    ] {
        let path = environment.iter().find(|(name, _)| *name == source)
            .expect("private directory defined above").1.clone();
        environment.push((key, path));
    }
    Ok(environment)
}

fn absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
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
    server_script: Option<PathBuf>,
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
        let mut environment = private_environment(&root)?;
        environment.push(("FACTORY_RTK_BIN", factory_opencode::rtk::binary(&root).await?));
        factory_opencode::native_access::configure_broker(&root.join("config/opencode"))?;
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
            server_script: None,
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
        runtime.server_script = Some(factory_opencode::isolated_runtime::prepare(&root, &runtime.binary).await?);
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

    pub fn configuration_directory(&self) -> PathBuf {
        self.environment.iter().find(|(key,_)|*key=="OPENCODE_CONFIG_DIR")
            .expect("private configuration directory defined").1.clone()
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.binary);
        command
            .env_clear()
            .envs(self.environment.iter().map(|(key, path)| (*key, path)))
            // The central service hosts credentials and Factory sessions. It
            // loads only explicit private per-location Factory documents, never
            // project configs in the workspace or its ancestors. XDG/HOME alone do not
            // stop OpenCode 2.4.1's upward configuration discovery.
            .env("OPENCODE_CONFIG_PROJECT_DISABLE", "true")
            .env("OPENCODE_DISABLE_CLAUDE_CODE", "true")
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
        }
        command
    }

    async fn spawn(&mut self) -> Result<()> {
        let root = self.workspace.parent().context("Missing OpenCode runtime directory")?;
        let log = root.join("opencode-startup.log");
        let output = tempfile::NamedTempFile::new_in(root)?;
        factory_platform::private_file(output.path())?;
        let output = output.persist(&log)?;
        let mut child = factory_opencode::isolated_runtime::server_command(
            self.command(),
            self.server_script.as_deref().context("Missing isolated OpenCode server")?,
            factory_opencode::isolated_runtime::Scope::Central, self.port,
        )
            .stdout(Stdio::from(output.try_clone()?))
            .stderr(Stdio::from(output))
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
                    "Factory-owned OpenCode exited during startup. Diagnose: {}", log.display()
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
                        // /api/info only proves the HTTP server is listening.
                        // Native provider plugins initialize separately; do not
                        // expose Factory model status before their RPC is ready.
                        let ready = client.post(format!(
                            "{}/api/rpc/yoloforge.native-auth/ready", self.url()
                        ))
                            .basic_auth("opencode", Some(&self.password))
                            .timeout(Duration::from_secs(3))
                            .json(&serde_json::json!({"input":{}}))
                            .send().await;
                        if let Ok(response) = ready {
                            if response.status().is_success()
                                && response.json::<serde_json::Value>().await
                                    .is_ok_and(|value| native_auth_ready(&value)) {
                                return Ok(());
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(15), readiness)
            .await
            .with_context(|| format!("Factory-owned OpenCode is not ready. Diagnose: {}", log.display()))??;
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

fn native_auth_ready(value: &serde_json::Value) -> bool {
    value["output"]["ready"] == true
}

#[cfg(test)]
mod tests {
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
        assert_eq!(fs::metadata(&config).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&marker).unwrap().permissions().mode() & 0o777, 0o644);
        assert_eq!(fs::read_to_string(&marker).unwrap(), "keep");

        let other = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        fs::set_permissions(external.path(), fs::Permissions::from_mode(0o755)).unwrap();
        symlink(external.path(), other.path().join("config")).unwrap();
        assert!(private_environment(other.path()).is_err());
        assert_eq!(fs::metadata(external.path()).unwrap().permissions().mode() & 0o777, 0o755);
    }

    #[test]
    fn native_provider_readiness_requires_the_registered_rpc() {
        assert!(native_auth_ready(&serde_json::json!({"output":{"ready":true}})));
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
            let environment = command.get_envs().collect::<std::collections::BTreeMap<_, _>>();
            let env = |key| environment.get(std::ffi::OsStr::new(key)).copied().flatten();
            assert_eq!(env("OPENCODE_CONFIG_DIR"), Some(private_config.as_os_str()));
            assert_eq!(env("OPENCODE_CONFIG_PROJECT_DISABLE"), Some(std::ffi::OsStr::new("true")));
            assert_eq!(env("OPENCODE_DISABLE_CLAUDE_CODE"), Some(std::ffi::OsStr::new("true")));
            assert_eq!(env("OPENCODE_CONFIG"), None);
            assert_eq!(env("OPENCODE_CONFIG_CONTENT"), None);
            assert_eq!(env("HOME"), Some(private_root.join("home").as_os_str()));
            assert_eq!(env("USERPROFILE"), env("HOME"));
            assert_eq!(env("APPDATA"), env("XDG_CONFIG_HOME"));
            assert_eq!(env("LOCALAPPDATA"), env("XDG_DATA_HOME"));
            assert_eq!(command.get_current_dir(), Some(workspace.as_path()));
        }
        assert_eq!(fs::read_to_string(config.join("opencode.json")).unwrap(), "not JSON");
        assert_eq!(fs::read_to_string(ancestor_config).unwrap(), "also not JSON");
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
