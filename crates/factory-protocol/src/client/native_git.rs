//! Native Git smart HTTP over the existing Factory origin and credentials.
//! Git negotiates existing objects directly. No bundles, temporary repositories,
//! persistent remotes, credential helpers, branches or working files are changed.
use super::*;
use std::{path::Path, process::Stdio};

impl FactoryClient {
    pub fn git_remote_url(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>) -> String {
        match runner {
            Some((runner,_))=>format!("{}/v1/runners/{runner}/git/{project}",self.base),
            None=>format!("{}/v1/projects/{project}/git",self.base),
        }
    }

    async fn git_transfer(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>,
        repository: &Path, operation: &str, specs: &[String], object_oid: &str, refetch: bool) -> Result<()> {
        let remote=self.git_remote_url(project,runner);
        let mut command=factory_platform::background_command("git");
        for (key,_) in std::env::vars_os().filter(|(key,_)|key.to_string_lossy().starts_with("GIT_")) {
            command.env_remove(key);
        }
        command.args(["-c","core.longpaths=true","-c","core.hooksPath=/dev/null",
            "-c","core.fsmonitor=false","-c","credential.helper=",
            "-c","http.followRedirects=false","-c","http.proxy=","-c","http.sslVerify=true",
            "-c","fetch.fsckObjects=true","-c","gc.auto=0",
            "-c","http.lowSpeedLimit=1","-c","http.lowSpeedTime=60"]);
        // Avoid Git for Windows' explicit long GIT_DIR limit for bare caches.
        if repository.join("HEAD").is_file() && repository.join("objects").is_dir()
            && !repository.join(".git").exists() {
            command.current_dir(repository.parent().context("Git repository parent missing")?)
                .arg("--git-dir").arg(repository.file_name().context("Git repository name missing")?);
        } else {
            command.arg("-C").arg(factory_platform::git_path(repository)?.as_ref());
        }
        // Headers are process environment, never command-line arguments, URLs,
        // repository configuration, diagnostic text or persisted credential files.
        let mut headers=self.git_headers.as_ref().clone();
        headers.push(format!("x-factory-git-object-format: {}",if object_oid.len()==64 {"sha256"} else {"sha1"}));
        if let Some((_,registration))=runner {
            headers.push(format!("{RUNNER_HEADER}: {registration}"));
        }
        command.env("GIT_CONFIG_COUNT",(headers.len()+1).to_string())
            .env("GIT_CONFIG_KEY_0",format!("http.{remote}/.extraHeader"))
            .env("GIT_CONFIG_VALUE_0","");
        for (index,value) in headers.iter().enumerate() {
            command.env(format!("GIT_CONFIG_KEY_{}",index+1),format!("http.{remote}/.extraHeader"))
                .env(format!("GIT_CONFIG_VALUE_{}",index+1),value);
        }
        if refetch {
            command.args(["-c", "core.commitGraph=false", "-c", "fetch.writeCommitGraph=false"]);
        }
        command.env("GIT_TERMINAL_PROMPT","0").env("GIT_ASKPASS","").env("LC_ALL","C").arg(operation);
        match operation {
            "fetch"=>{
                command.args(["--atomic","--no-tags","--no-write-fetch-head"]);
                if refetch { command.arg("--refetch"); }
            },
            "push"=>{command.args(["--atomic","--porcelain"]);},
            _=>anyhow::bail!("Unsupported Factory Git operation"),
        }
        let errors=tempfile::tempfile()?;
        command.arg("--").arg(&remote).args(specs)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(errors.try_clone()?);
        let status=factory_platform::process::status(command,Duration::from_secs(15*60)).await
            .map_err(|error|if error.kind()==std::io::ErrorKind::TimedOut {
                anyhow::Error::new(ClientError::RequestTimeout)
            } else {error.into()})?;
        if !status.success() {
            use std::io::{Read,Seek,SeekFrom};
            let mut errors=errors;
            errors.seek(SeekFrom::Start(0))?;
            let mut diagnostic=String::new();
            errors.take(8192).read_to_string(&mut diagnostic)?;
            let diagnostic=diagnostic.to_ascii_lowercase();
            let cause=if diagnostic.contains("403") || diagnostic.contains("401") || diagnostic.contains("authentication failed") {
                "Factory rejected the existing device credentials or project access"
            } else if transport_failure(&diagnostic) {
                return Err(ClientError::Transport("Factory Git HTTPS connection interrupted; automatic retry follows".into()).into());
            } else if diagnostic.contains("not found") || diagnostic.contains("404") || diagnostic.contains("410") {
                "Factory and client must be updated together for native Git synchronization"
            } else if diagnostic.contains("certificate") {
                "Factory TLS certificate validation failed"
            } else if diagnostic.contains("remote rejected") {
                "Factory rejected the transport ref; main and tags require the integration workflow"
            } else {"Git object transfer failed; repository contents and permissions must be checked"};
            let message=format!("Factory git {operation} failed (exit {}): {cause}",status.code().unwrap_or(-1));
            if factory_platform::checkout_recovery::damaged_objects(&diagnostic) {
                return Err(factory_platform::checkout_recovery::ObjectFailure(message).into());
            }
            anyhow::bail!("{message}");
        }
        Ok(())
    }

    pub async fn fetch_git_commit(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>,
        repository: &Path, oid: &str) -> Result<()> {
        ensure!(valid_git_oid(oid),"Invalid Factory commit");
        self.git_transfer(project,runner,repository,"fetch",
            &[format!("refs/factory/commits/{oid}:refs/factory/commits/{oid}")],oid,false).await
    }

    /// Fetch full reachable objects without trusting negotiation from damaged
    /// local refs. No user refs, index, config or working files are modified.
    pub async fn refetch_checkout_commit(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>,
        repository: &Path, oid: &str, confirmed: bool) -> Result<()> {
        ensure!(valid_git_oid(oid),"Invalid recovery commit");
        let source=if confirmed {format!("refs/factory/commits/{oid}")} else {oid.to_owned()};
        self.git_transfer(project,runner,repository,"fetch",
            &[format!("{source}:refs/factory/commits/{oid}")],oid,true).await
    }

    pub async fn push_git_objects(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>,
        repository: &Path, objects: &[String]) -> Result<()> {
        ensure!(objects.iter().all(|oid|valid_git_oid(oid)),"Invalid Factory Git object");
        if objects.is_empty() {return Ok(());}
        self.git_transfer(project,runner,repository,"push",&objects.iter()
            .map(|oid|format!("{oid}:refs/factory/incoming/{oid}")).collect::<Vec<_>>(),&objects[0],false).await
    }

    pub(super) async fn fetch_git_tags(&self, project: ProjectId, runner: Option<(RunnerId,RegistrationId)>,
        repository: &Path, tags: &factory_platform::git_tags::Tags) -> Result<()> {
        if tags.is_empty() {return Ok(());}
        self.git_transfer(project,runner,repository,"fetch",&tags.iter()
            .map(|(name,oid)|format!("{oid}:{name}")).collect::<Vec<_>>(),tags.values().next().unwrap(),false).await
    }

    pub async fn submit_git_integration<T:Serialize+?Sized>(&self, path:&str,
        registration:Option<RegistrationId>, input:&T) -> Result<project_sync::Integration,ClientError> {
        let mut request=self.http.put(format!("{}{path}",self.base)).query(input);
        if let Some(registration)=registration {request=request.header(RUNNER_HEADER,registration.to_string());}
        Self::decode(request.body("").send().await).await
    }
}

fn transport_failure(diagnostic: &str) -> bool {
    ["could not resolve","failed to connect","connection reset","connection timed out","operation timed out",
        "broken pipe","network is unreachable","cannot decrypt peer's message","decryption failed",
        "tls connection was non-properly terminated","unexpected eof","early eof"]
        .iter().any(|cause|diagnostic.contains(cause))
}

#[cfg(test)]
#[path = "../../tests/unit/client/git_transport_failures.rs"]
mod tests;
