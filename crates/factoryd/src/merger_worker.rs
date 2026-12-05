//! Internal execution worker, separate from the HTTP server and user runners.
use anyhow::{Context,Result};
use factory_core::{RunnerId,DeviceRole};
use std::{path::{Path,PathBuf},io::Write,process::Stdio};

pub struct Runtime {
    child: tokio::process::Child,
    command: tokio::process::Command,
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file=tempfile::NamedTempFile::new_in(path.parent().context("Worker directory missing")?)?;
    factory_platform::private_file(file.path())?;
    file.write_all(bytes)?;file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

impl Runtime {
    pub fn start(database: &Path, store: &factoryd::store::Store, listen: std::net::SocketAddr) -> Result<Option<Self>> {
        let external=std::env::var_os("FACTORY_MERGER_EXTERNAL").is_some_and(|v|v=="1");
        let binary=std::env::var_os("FACTORY_MERGER_WORKER_BIN").map(PathBuf::from)
            .unwrap_or(std::env::current_exe()?.with_file_name(if cfg!(windows) {"factory-runner.exe"} else {"factory-runner"}));
        if !external && !binary.is_file() {
            eprintln!("Factory Merger unavailable: install factory-runner beside factoryd or set FACTORY_MERGER_WORKER_BIN");
            return Ok(None);
        }
        let mut directory=database.as_os_str().to_os_string();directory.push(".merger");
        let root=std::env::var_os("FACTORY_MERGER_WORKER_DIRECTORY").map(PathBuf::from).unwrap_or_else(||PathBuf::from(directory));
        factory_platform::private_dir(&root)?;
        let root=root.canonicalize()?;
        let id_file=root.join("worker-id");
        let id:RunnerId=if id_file.exists() {
            std::fs::read_to_string(&id_file)?.trim().parse().context("Invalid internal Merger worker ID")?
        } else {
            let id=RunnerId::new();write_private(&id_file,id.to_string().as_bytes())?;id
        };
        let token_file=root.join("worker-token");
        if !token_file.exists() {
            let credential=store.create_device(factory_protocol::CreateDevice {
                name:"Factory Merger Worker".into(),role:DeviceRole::Runner,runner_id:Some(id),
            }).map_err(|e|anyhow::anyhow!("Cannot create Merger worker credential: {e:?}"))?;
            write_private(&token_file,credential.token.as_bytes())?;
        }
        factory_platform::ensure_private(&token_file)?;
        let port=std::net::TcpListener::bind(("127.0.0.1",0))?.local_addr()?.port();
        let config=root.join("runtime.json");
        let mut value=if external && config.exists() {serde_json::from_slice(&std::fs::read(&config)?)?}
            else {serde_json::json!({"port":port})};
        value["model_key_file"]=serde_json::json!(&token_file);
        if let Some(binary)=std::env::var_os("FACTORY_OPENCODE_BIN") {value["binary"]=serde_json::json!(PathBuf::from(binary));}
        let bytes=serde_json::to_vec(&value)?;
        if !std::fs::read(&config).is_ok_and(|old|old==bytes) {write_private(&config,&bytes)?;}
        if external {return Ok(None);}
        let host=if listen.is_ipv6() {"[::1]"} else {"127.0.0.1"};
        let mut command=tokio::process::Command::new(binary);
        command.args(["--server",&format!("http://{host}:{}",listen.port()),"--id",&id.to_string(),
                "--name","Factory Merger Worker","--location","server","--managed-opencode"])
            .arg(config).arg("--journal").arg(root.join("journal.sqlite3"))
            .arg("--workspace-root").arg(root.join("workspaces"))
            .env_remove("FACTORY_TOKEN").env_remove("DATABASE_URL").env("FACTORY_TOKEN_FILE",&token_file)
            .env("FACTORY_MERGER_WORKER","1")
            .stdin(Stdio::null()).kill_on_drop(true);
        let child=command.spawn()?;
        Ok(Some(Self {child,command}))
    }

    pub async fn stop(&mut self) {
        let _=self.child.kill().await;
        let _=self.child.wait().await;
    }

    pub async fn supervise(&mut self) {
        loop {
            let result=self.child.wait().await;
            eprintln!("Factory Merger worker stopped: {result:?}; restarting in 3 seconds");
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            loop {
                match self.command.spawn() {
                    Ok(child)=>{self.child=child;break;},
                    Err(error)=>{
                        eprintln!("Factory Merger worker could not restart: {error}");
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    },
                }
            }
        }
    }
}
