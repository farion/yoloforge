use anyhow::{Context,Result,ensure};
use factory_core::*;
use factory_protocol::{client::FactoryClient,project_checks as wire,project_sync};
use std::{path::Path,process::Stdio,sync::{Arc,atomic::{AtomicU64,Ordering}},time::Duration};
use tokio::{io::{AsyncRead,AsyncReadExt},process::Command,sync::mpsc};

#[tokio::test]
async fn engineer_history_uses_the_runner_scoped_route_and_registration() {
    use axum::{http::{HeaderMap,StatusCode},routing::get,Json,Router};
    let runner=RunnerId::new();let command=CommandId::new();let registration=RegistrationId::new();
    let expected=registration.to_string();
    let app=Router::new().route(&format!("/v1/runners/{runner}/commands/{command}/validations"),
        get(move |headers:HeaderMap| {
            let expected=expected.clone();
            async move {
                assert_eq!(headers.get(factory_protocol::RUNNER_HEADER).unwrap(),expected.as_str());
                assert!(headers.get("authorization").is_some());
                Json(serde_json::json!([]))
            }
        })).fallback(||async {StatusCode::FORBIDDEN});
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),&"t".repeat(32)).unwrap();
    let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
    assert!(client.runner_project_check_runs(runner,registration,command).await.unwrap().is_empty());
    server.abort();
}

pub(crate) fn cache(root:&Path,project:ProjectId) -> Result<std::path::PathBuf> {
    let base=root.join("project-automation");
    factory_platform::private_dir(&base)?;
    let path=base.join(project.to_string());
    factory_platform::private_dir(&path)?;
    Ok(path)
}

pub(crate) async fn publish_engineer(client: &FactoryClient,runner: RunnerId,reg: RegistrationId,
    checkout: &factory_protocol::releases::Checkout,command: CommandId) -> Result<()> {
    let checkout=checkout.clone();
    let (project,oid,_dir,bundle)=tokio::task::spawn_blocking(move || -> Result<_> {
        let (path,oid)=crate::releases::checked_checkout(&checkout)?;
        let (dir,bundle)=crate::project_sync::bundle(&path,&oid,None)?;
        Ok((checkout.project,oid,dir,bundle))
    }).await??;
    client.publish_engineer(runner,reg,project,&wire::Publish {command,oid},&bundle).await?;
    Ok(())
}

async fn pipe<R:AsyncRead+Unpin>(mut reader:R,sender:mpsc::Sender<Vec<u8>>) {
    let mut buffer=[0;8192];
    let mut pending=Vec::new();
    loop {
        match reader.read(&mut buffer).await {
            Ok(0)|Err(_)=>{
                if !pending.is_empty() {let _=sender.send(pending).await;}
                break;
            },
            Ok(n)=>{
                pending.extend_from_slice(&buffer[..n]);
                let ready=match std::str::from_utf8(&pending) {
                    Ok(_)=>pending.len(),
                    Err(error) if error.error_len().is_none()=>error.valid_up_to(),
                    Err(_)=>pending.len(), // Non-text output remains visible via lossy decoding.
                };
                if ready>0 {
                    let tail=pending.split_off(ready);
                    if sender.send(std::mem::replace(&mut pending,tail)).await.is_err() {break;}
                }
            },
        }
    }
}

async fn report(client:&FactoryClient,runner:RunnerId,reg:RegistrationId,id:RequestId,
    update:&wire::Update) -> Result<()> {
    // Same offset and bytes are safe to retry after an acknowledgement is lost.
    let mut last_error=String::new();
    for _ in 0..3 {
        match client.update_project_check(runner,reg,id,update).await {
            Ok(true)=>return Ok(()),
            Ok(false)=>return Err(ValidationInterrupted("Factory rejected the validation lease; execution stopped".into()).into()),
            Err(error)=>{
                last_error=format!("{error:#}");
                tokio::time::sleep(Duration::from_secs(1)).await;
            },
        }
    }
    Err(ValidationInterrupted(format!("Factory did not acknowledge validation updates after three attempts: {last_error}; execution stopped")).into())
}

#[derive(Debug)]
struct ValidationInterrupted(String);
impl std::fmt::Display for ValidationInterrupted {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {f.write_str(&self.0)}
}
impl std::error::Error for ValidationInterrupted {}

fn execution_error(offset:u64,error:&anyhow::Error)->wire::Update {
    let interrupted=error.downcast_ref::<ValidationInterrupted>().is_some();
    wire::Update {offset,log:format!("\nValidation execution error: {error:#}\n"),
        interrupted,exit_code:(!interrupted).then_some(2),script_error:!interrupted}
}

pub(crate) async fn execute(client:&FactoryClient,runner:RunnerId,reg:RegistrationId,job:wire::Job,cache_root:&Path) {
    let offset=Arc::new(AtomicU64::new(0));
    let mut heartbeat={
        let (client,offset,job)=(client.clone(),offset.clone(),job.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                report(&client,runner,reg,job.id,
                    &wire::Update{offset:offset.load(Ordering::SeqCst),..Default::default()}).await?;
            }
            #[allow(unreachable_code)]
            Ok::<(),anyhow::Error>(())
        })
    };
    let result=tokio::select! {
        result=tokio::time::timeout(Duration::from_secs(75*60),run(client,runner,reg,&job,&offset,cache_root))=>
            result.unwrap_or_else(|_|Err(anyhow::anyhow!("Validation exceeded 75 minutes; Project Engineer repair required"))),
        heartbeat_result=&mut heartbeat=>Err(match heartbeat_result {
            Ok(Err(error))=>error,
            other=>ValidationInterrupted(format!("Validation heartbeat stopped: {other:?}; execution stopped")).into(),
        }),
    };
    heartbeat.abort();
    if let Err(error)=result {
        let _=report(client,runner,reg,job.id,&execution_error(offset.load(Ordering::SeqCst),&error)).await;
    }
}

struct ProcessGroup(Option<u32>);
impl ProcessGroup {
    fn stop(&mut self) {
        if let Some(pid)=self.0.take() {
            #[cfg(unix)]
            unsafe {libc::kill(-(pid as i32),libc::SIGKILL);}
            #[cfg(windows)]
            let _=factory_platform::background_command("taskkill")
                .args(["/PID",&pid.to_string(),"/T","/F"]).spawn();
        }
    }
}
impl Drop for ProcessGroup {fn drop(&mut self) {self.stop();}}

fn validation_command(root:&Path) -> Command {
    let bash=std::path::PathBuf::from("bash");
    #[cfg(windows)]
    let bash={
        let mut bash=bash;
        // System32/bash.exe is a WSL launcher, not a native interpreter.
        // Prefer the Bash shipped with the Git installation on PATH.
        if let Some(paths)=std::env::var_os("PATH") {
            for directory in std::env::split_paths(&paths) {
                if !directory.join("git.exe").is_file() {continue;}
                if let Some(candidate)=[directory.join("bash.exe"),
                    directory.join("../bin/bash.exe"),directory.join("../../bin/bash.exe")]
                    .into_iter().find(|path|path.is_file()) {
                    bash=candidate;
                    break;
                }
            }
        }
        bash
    };
    let mut command=Command::from(factory_platform::background_command(&bash));
    // Let the OS set cwd and pass the tracked relative script path to MSYS.
    command.arg("--").arg(wire::SCRIPT).current_dir(root);
    command
}

async fn run(client:&FactoryClient,runner:RunnerId,reg:RegistrationId,job:&wire::Job,
    offset:&AtomicU64,cache_root:&Path) -> Result<()> {
    let directory=tempfile::Builder::new().prefix("factory-validation-").tempdir()?;
    let bundle=directory.path().join("candidate.bundle");
    client.sync_bundle(runner,reg,job.project,&project_sync::Download {oid:job.commit.clone(),from:None},&bundle).await?;
    let root=directory.path().join("source");
    let source=root.clone();
    let oid=job.commit.clone();
    tokio::task::spawn_blocking(move ||prepare(&source,&bundle,&oid)).await??;
    let script=root.join(wire::SCRIPT);
    let entry=crate::workspace::git(&root,&["ls-tree","-z",&job.commit,"--",wire::SCRIPT])?;
    ensure!(entry.starts_with("100644 blob ") || entry.starts_with("100755 blob "),
        "Validation script must be an ordinary tracked file");
    ensure!(script.is_file() && !script.is_symlink(),"Missing ordinary tracked .factory/validate.sh; Project Engineer setup required");
    let mut command=validation_command(&root);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    for (name,_) in std::env::vars_os() {
        let name_upper=name.to_string_lossy().to_ascii_uppercase();
        if matches!(name_upper.as_str(),"FACTORY_TOKEN"|"FACTORY_TOKEN_FILE"|"BASH_ENV"|"ENV"|
            "DATABASE_URL"|"TEST_DATABASE_URL"|"FACTORY_TEST_DATABASE_URL"|"FACTORY_TEST_POSTGRES_URL"|
            "PGHOST"|"PGPORT"|"PGDATABASE"|"PGUSER"|"PGPASSWORD"|"PGSERVICE"|
            "GIT_DIR"|"GIT_WORK_TREE"|"GIT_INDEX_FILE"|"GIT_OBJECT_DIRECTORY"|"GIT_COMMON_DIR"|
            "GIT_ALTERNATE_OBJECT_DIRECTORIES") {
            command.env_remove(name);
        }
    }
    let cache=cache(cache_root,job.project)?;
    command.env("FACTORY_VALIDATION_COMMIT",&job.commit)
        .env("FACTORY_VALIDATION_RUNNER_ID",runner.to_string())
        .env("FACTORY_VALIDATION_ID",job.id.to_string())
        .env("FACTORY_PROJECT_CACHE",crate::workspace::git_path(&cache)?.as_ref());
    #[cfg(unix)]
    command.process_group(0);
    let mut child=command.spawn().context("Cannot start validation Bash interpreter")?;
    let mut group=ProcessGroup(child.id());
    let (sender,mut receiver)=mpsc::channel(16);
    let stdout=tokio::spawn(pipe(child.stdout.take().context("Missing stdout")?,sender.clone()));
    let stderr=tokio::spawn(pipe(child.stderr.take().context("Missing stderr")?,sender));
    let outcome=async {
        let mut finished=None;
        loop {
            let bytes=tokio::select! {
                status=child.wait(),if finished.is_none()=>{
                    finished=Some(status?);
                    group.stop();
                    continue;
                },
                bytes=receiver.recv()=>match bytes {Some(bytes)=>bytes,None=>break},
            };
            let log=String::from_utf8_lossy(&bytes).into_owned();
            report(client,runner,reg,job.id,&wire::Update {offset:offset.load(Ordering::SeqCst),
                log:log.clone(),..Default::default()}).await?;
            offset.fetch_add(log.len() as u64,Ordering::SeqCst);
        }
        stdout.await?;
        stderr.await?;
        let status=match finished {Some(status)=>status,None=>child.wait().await?};
        group.stop();
        if status.success() {
            let source=root.clone();let oid=job.commit.clone();
            tokio::task::spawn_blocking(move || -> Result<()> {
                ensure!(crate::workspace::git(&source,&["rev-parse","HEAD"])?==oid,
                    "Validator changed its pinned commit");
                ensure!(crate::workspace::git(&source,&["diff","--name-only","HEAD","--"])?.is_empty(),
                    "Validator modified tracked source files; validation cannot authorize integration");
                Ok(())
            }).await??;
        }
        // A validator may explicitly use exit 2 for tooling/setup problems.
        // Other failures are diagnosed by the Engineer before code repair.
        report(client,runner,reg,job.id,&wire::Update {offset:offset.load(Ordering::SeqCst),
            exit_code:Some(status.code().unwrap_or(-1)),script_error:status.code()==Some(2),
            ..Default::default()}).await
    }.await;
    if outcome.is_err() {
        #[cfg(unix)]
        if let Some(pid)=child.id() {unsafe {libc::kill(-(pid as i32),libc::SIGKILL);}}
        let _=child.kill().await;
    }
    outcome
}

fn prepare(root:&Path,bundle:&Path,oid:&str) -> Result<()> {
    ensure!(valid_git_oid(oid),"Invalid validation commit");
    std::fs::create_dir(root)?;
    // Checkout preparation is separate from the validation script's own budget.
    // Do not copy machine-specific templates into this disposable repository.
    crate::workspace::git_with_timeout(root,&["init","--quiet","--template=",
        if oid.len()==64 {"--object-format=sha256"} else {"--object-format=sha1"}],
        &[],Duration::from_secs(30))?;
    crate::project_sync::import(root,oid,bundle)?;
    crate::workspace::git(root,&["-c","core.hooksPath=/dev/null","checkout","--detach",oid])?;
    ensure!(crate::workspace::git(root,&["rev-parse","HEAD"])?==oid,"Validation checkout differs from candidate");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn validation_bash_uses_relative_script_and_preserves_failures() {
        let directory=tempfile::tempdir().unwrap();
        let root=directory.path().join("checkout with spaces");
        std::fs::create_dir_all(root.join(".factory")).unwrap();
        for code in [0,7] {
            std::fs::write(root.join(wire::SCRIPT),
                format!("printf 'validation fixture\\n'\nprintf 'diagnostic\\n' >&2\nexit {code}\n")).unwrap();
            let mut command=validation_command(&root);
            assert_eq!(command.as_std().get_args().collect::<Vec<_>>(),
                vec![std::ffi::OsStr::new("--"),std::ffi::OsStr::new(wire::SCRIPT)]);
            assert_eq!(command.as_std().get_current_dir(),Some(root.as_path()));
            let output=command.output().await.unwrap();
            assert_eq!(output.status.code(),Some(code), "Bash stderr: {}",
                String::from_utf8_lossy(&output.stderr));
            assert!(String::from_utf8_lossy(&output.stdout).contains("validation fixture"));
            assert!(String::from_utf8_lossy(&output.stderr).contains("diagnostic"));
        }
    }

    #[test]
    fn lease_and_reporting_failures_request_an_automatic_retry_not_code_repair() {
        let error=anyhow::Error::new(ValidationInterrupted("Factory unavailable".into()))
            .context("Cannot publish validation output");
        let update=execution_error(42,&error);
        assert_eq!(update.offset,42);
        assert_eq!(update.state(),Ok("interrupted"));
        assert_eq!(update.exit_code,None);
        assert!(!update.script_error);
        assert!(update.log.contains("Factory unavailable"));
        let setup=execution_error(0,&anyhow::anyhow!("Missing ordinary tracked .factory/validate.sh"));
        assert_eq!(setup.state(),Ok("script_error"));
        assert_eq!(setup.exit_code,Some(2));
    }
    #[test]
    fn validation_workspace_is_an_exact_isolated_commit_and_preserves_checkout_edits() {
        let directory=tempfile::tempdir().unwrap();
        let repo=directory.path().join("repo");std::fs::create_dir(&repo).unwrap();
        let git=|args:&[&str]|crate::workspace::git(&repo,args).unwrap();
        git(&["init","--quiet"]);git(&["config","user.name","Test"]);git(&["config","user.email","test@example.com"]);
        std::fs::write(repo.join("value"),"committed").unwrap();
        git(&["add","."]);git(&["commit","-qm","fixture"]);
        let oid=git(&["rev-parse","HEAD"]);
        std::fs::write(repo.join("value"),"uncommitted").unwrap();
        let bundle=directory.path().join("candidate.bundle");
        let reference=format!("refs/factory/commits/{oid}");
        git(&["update-ref",&reference,&oid]);
        git(&["bundle","create",crate::workspace::git_path(&bundle).unwrap().as_ref(),&reference]);
        let source=directory.path().join("validation");
        prepare(&source,&bundle,&oid).unwrap();
        assert!(!source.join(".git/hooks").exists(), "Validation must not copy Git templates");
        assert_eq!(std::fs::read_to_string(source.join("value")).unwrap(),"committed");
        assert_eq!(std::fs::read_to_string(repo.join("value")).unwrap(),"uncommitted");
    }
}
