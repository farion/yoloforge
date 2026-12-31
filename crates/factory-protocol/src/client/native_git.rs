//! Native Git smart HTTP over the existing Factory origin and credentials.
//! Git negotiates existing objects directly. No bundles, temporary repositories,
//! persistent remotes, credential helpers, branches or working files are changed.
use super::*;
use factory_platform::checkout_recovery as recovery;
use std::{path::Path, process::Stdio};

mod lfs_upload;

pub(super) const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug)]
pub(super) struct GraphFailure;

impl std::fmt::Display for GraphFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Git-Commit-Graph ist unvollständig")
    }
}

// Only report known causes. Git stderr can contain URLs, credentials and remote text.
fn transfer_failure(operation: &str, exit: i32, stderr: &[u8]) -> anyhow::Error {
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    let has = |patterns: &[&str]| patterns.iter().any(|p| text.contains(p));
    let http = ["returned error: ", "http "]
        .into_iter()
        .flat_map(|prefix| text.split(prefix).skip(1))
        .filter_map(|s| {
            s.split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u16>()
                .ok()
        })
        .find(|code| (400..600).contains(code));
    let graph = recovery::damaged_graph(&text);
    let objects = recovery::damaged_objects(&text);
    let cause = if graph {
        GraphFailure.to_string()
    } else if matches!(http, Some(401 | 403)) || text.contains("authentication failed") {
        "Factory hat die Anmeldung oder den Projektzugriff abgelehnt".into()
    } else if let Some(code) = http {
        format!("Factory-Git-Endpunkt antwortet mit HTTP {code}")
    } else if has(&["couldn't find remote ref", "not our ref"]) {
        "Factory stellt die angeforderte Git-Referenz nicht bereit".into()
    } else if has(&["no space left", "disk full"]) {
        "Speicherplatz für Git-Objekte erschöpft".into()
    } else if has(&[
        "permission denied",
        "access is denied",
        "insufficient permission",
    ]) {
        "Git meldet einen verweigerten Zugriff".into()
    } else if text.contains("cannot lock ref") {
        "Git konnte die Referenz nicht sperren".into()
    } else if text.contains("certificate") {
        "TLS-Zertifikat der Factory konnte nicht geprüft werden".into()
    } else if text.contains("could not resolve") {
        "DNS-Auflösung der Factory fehlgeschlagen".into()
    } else if has(&["timed out", "timeout"]) {
        "Zeitüberschreitung beim Git-Transfer".into()
    } else if has(&["failed to connect", "couldn't connect"]) {
        "Verbindung zur Factory fehlgeschlagen".into()
    } else if has(&[
        "early eof",
        "unexpected disconnect",
        "connection reset",
        "transfer closed",
        "curl 18 ",
        "curl 56 ",
    ]) {
        "Git-Verbindung während der Übertragung abgebrochen".into()
    } else if transport_failure(&text) {
        "Git-Verbindung während der Übertragung abgebrochen".into()
    } else if text.contains("remote rejected") {
        "Factory hat die Git-Referenz abgelehnt".into()
    } else if objects {
        "Git konnte die benötigten Objekte oder Referenzen nicht lesen".into()
    } else if has(&[
        "index-pack failed",
        "invalid index-pack output",
        "unpack failed",
    ]) {
        "Git konnte das empfangene Objektpaket nicht verarbeiten".into()
    } else {
        "Git hat die Übertragung abgebrochen".into()
    };
    let message = format!("Factory git {operation} failed (exit {exit}): {cause}");
    if graph {
        anyhow::Error::msg(GraphFailure).context(recovery::ObjectFailure(message))
    } else if objects {
        recovery::ObjectFailure(message).into()
    } else if http.is_none() && !text.contains("certificate") && transport_failure(&text) {
        ClientError::Transport(message).into()
    } else {
        anyhow::Error::msg(message)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/native_git.rs"]
mod tests;

impl FactoryClient {
    pub fn git_remote_url(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
    ) -> String {
        match runner {
            Some((runner, _)) => format!("{}/v1/runners/{runner}/git/{project}", self.base),
            None => format!("{}/v1/projects/{project}/git", self.base),
        }
    }

    async fn git_transfer(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repository: &Path,
        operation: &str,
        specs: &[String],
        object_oid: &str,
        refetch: bool,
    ) -> Result<()> {
        let remote = self.git_remote_url(project, runner);
        let mut command = factory_platform::background_command("git");
        for (key, _) in
            std::env::vars_os().filter(|(key, _)| key.to_string_lossy().starts_with("GIT_"))
        {
            command.env_remove(key);
        }
        command.args([
            "-c",
            "core.longpaths=true",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "credential.helper=",
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.proxy=",
            "-c",
            "http.sslVerify=true",
            "-c",
            "fetch.fsckObjects=true",
            "-c",
            "gc.auto=0",
            "-c",
            "http.lowSpeedLimit=1",
            "-c",
            "http.lowSpeedTime=60",
        ]);
        // Avoid Git for Windows' explicit long GIT_DIR limit for bare caches.
        if repository.join("HEAD").is_file()
            && repository.join("objects").is_dir()
            && !repository.join(".git").exists()
        {
            command
                .current_dir(
                    repository
                        .parent()
                        .context("Git repository parent missing")?,
                )
                .arg("--git-dir")
                .arg(
                    repository
                        .file_name()
                        .context("Git repository name missing")?,
                );
        } else {
            command
                .arg("-C")
                .arg(factory_platform::git_path(repository)?.as_ref());
        }
        // Headers are process environment, never command-line arguments, URLs,
        // repository configuration, diagnostic text or persisted credential files.
        let mut headers = self.git_headers.as_ref().clone();
        headers.push(format!(
            "x-factory-git-object-format: {}",
            if object_oid.len() == 64 {
                "sha256"
            } else {
                "sha1"
            }
        ));
        if let Some((_, registration)) = runner {
            headers.push(format!("{RUNNER_HEADER}: {registration}"));
        }
        command
            .env("GIT_CONFIG_COUNT", (headers.len() + 1).to_string())
            .env("GIT_CONFIG_KEY_0", format!("http.{remote}/.extraHeader"))
            .env("GIT_CONFIG_VALUE_0", "");
        for (index, value) in headers.iter().enumerate() {
            command
                .env(
                    format!("GIT_CONFIG_KEY_{}", index + 1),
                    format!("http.{remote}/.extraHeader"),
                )
                .env(format!("GIT_CONFIG_VALUE_{}", index + 1), value);
        }
        if refetch {
            command.args([
                "-c",
                "core.commitGraph=false",
                "-c",
                "fetch.writeCommitGraph=false",
            ]);
        }
        command
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("LC_ALL", "C")
            .arg(operation);
        match operation {
            "fetch" => {
                // Git suppresses transfer progress when stderr is not a TTY.
                command.args([
                    "--progress",
                    "--atomic",
                    "--no-tags",
                    "--no-write-fetch-head",
                ]);
                if refetch {
                    command.arg("--refetch");
                }
            }
            "push" => {
                command.args(["--progress", "--atomic", "--porcelain"]);
            }
            _ => anyhow::bail!("Unsupported Factory Git operation"),
        }
        let (display_stdout, errors) = factory_platform::process::capture(&mut command)?;
        command
            .arg("--")
            .arg(&remote)
            .args(specs)
            .stdin(Stdio::null());
        let status = factory_platform::process::status_observed(
            command,
            TRANSFER_TIMEOUT,
            &project.to_string(),
            display_stdout,
            errors.try_clone()?,
        )
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::TimedOut {
                anyhow::Error::new(ClientError::RequestTimeout)
            } else {
                error.into()
            }
        })?;
        if !status.success() {
            use std::io::{Read, Seek, SeekFrom};
            let mut errors = errors;
            // Progress may exceed the diagnostic budget before the final
            // error is printed. Keep the end of stderr for classification.
            let start = errors.metadata()?.len().saturating_sub(8192);
            errors.seek(SeekFrom::Start(start))?;
            let mut diagnostic = Vec::new();
            errors.take(8192).read_to_end(&mut diagnostic)?;
            return Err(transfer_failure(
                operation,
                status.code().unwrap_or(-1),
                &diagnostic,
            ));
        }
        Ok(())
    }

    pub async fn fetch_git_commit(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repository: &Path,
        oid: &str,
    ) -> Result<()> {
        ensure!(valid_git_oid(oid), "Invalid Factory commit");
        self.git_transfer(
            project,
            runner,
            repository,
            "fetch",
            &[format!(
                "refs/factory/commits/{oid}:refs/factory/commits/{oid}"
            )],
            oid,
            false,
        )
        .await
    }

    /// Fetch full reachable objects without trusting negotiation from damaged
    /// local refs. No user refs, index, config or working files are modified.
    pub async fn refetch_checkout_commit(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repository: &Path,
        oid: &str,
        confirmed: bool,
    ) -> Result<()> {
        ensure!(valid_git_oid(oid), "Invalid recovery commit");
        let source = if confirmed {
            format!("refs/factory/commits/{oid}")
        } else {
            oid.to_owned()
        };
        self.git_transfer(
            project,
            runner,
            repository,
            "fetch",
            &[format!("{source}:refs/factory/commits/{oid}")],
            oid,
            true,
        )
        .await
    }

    pub async fn push_git_objects(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repository: &Path,
        objects: &[String],
    ) -> Result<()> {
        ensure!(
            objects.iter().all(|oid| valid_git_oid(oid)),
            "Invalid Factory Git object"
        );
        if objects.is_empty() {
            return Ok(());
        }
        factory_platform::sync_cli::scope(
            project,
            lfs_upload::before_submission(repository, objects),
        )
        .await?;
        self.git_transfer(
            project,
            runner,
            repository,
            "push",
            &objects
                .iter()
                .map(|oid| format!("{oid}:refs/factory/incoming/{oid}"))
                .collect::<Vec<_>>(),
            &objects[0],
            false,
        )
        .await
    }

    pub(super) async fn fetch_git_tags(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repository: &Path,
        tags: &factory_platform::git_tags::Tags,
    ) -> Result<()> {
        if tags.is_empty() {
            return Ok(());
        }
        self.git_transfer(
            project,
            runner,
            repository,
            "fetch",
            &tags
                .iter()
                .map(|(name, oid)| format!("{oid}:{name}"))
                .collect::<Vec<_>>(),
            tags.values().next().unwrap(),
            false,
        )
        .await
    }

    pub async fn submit_git_integration<T: Serialize + ?Sized>(
        &self,
        path: &str,
        registration: Option<RegistrationId>,
        input: &T,
    ) -> Result<project_sync::Integration, ClientError> {
        let mut request = self.http.put(format!("{}{path}", self.base)).query(input);
        if let Some(registration) = registration {
            request = request.header(RUNNER_HEADER, registration.to_string());
        }
        Self::decode(request.body("").send().await).await
    }
}

fn transport_failure(diagnostic: &str) -> bool {
    [
        "could not resolve",
        "failed to connect",
        "connection reset",
        "connection timed out",
        "operation timed out",
        "broken pipe",
        "network is unreachable",
        "cannot decrypt peer's message",
        "decryption failed",
        "tls connection was non-properly terminated",
        "unexpected eof",
        "early eof",
    ]
    .iter()
    .any(|cause| diagnostic.contains(cause))
}

#[cfg(test)]
#[path = "../../tests/unit/client/git_transport_failures.rs"]
mod transport_tests;
