use anyhow::{ensure, Context, Result};
use std::{
    io::{Read, Seek, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

#[cfg(test)]
#[path = "../../../tests/unit/client/lfs_upload.rs"]
mod tests;

fn git(repository: &Path) -> Command {
    let mut command = factory_platform::background_command("git");
    command
        .current_dir(repository)
        .env("GIT_TERMINAL_PROMPT", "0");
    command
}

async fn output(repository: &Path, args: &[&str]) -> Result<String> {
    let mut command = git(repository);
    let (mut stdout, stderr) = factory_platform::process::capture(&mut command)?;
    command.args(args).stdin(Stdio::null());
    let status = observed_status(command, Duration::from_secs(60), &stdout, &stderr)
        .await
        .context("Git konnte die LFS-Objekte nicht ermitteln")?;
    ensure!(
        status.success(),
        "Git konnte die LFS-Konfiguration oder die LFS-Objekte des Commits nicht lesen"
    );
    stdout.rewind()?;
    let mut bytes = Vec::new();
    stdout.read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

async fn observed_status(
    command: Command,
    timeout: Duration,
    stdout: &std::fs::File,
    stderr: &std::fs::File,
) -> std::io::Result<std::process::ExitStatus> {
    if let Some(project) = factory_platform::sync_cli::current_project() {
        factory_platform::process::status_observed(
            command,
            timeout,
            &project,
            stdout.try_clone()?,
            stderr.try_clone()?,
        )
        .await
    } else {
        factory_platform::process::status(command, timeout).await
    }
}

/// The Factory Git transport carries Git objects, not Forgejo LFS content.
/// Publish the exact snapshot's LFS objects first, using the existing Git LFS
/// client and its credential configuration. No Git reference is moved here.
pub(super) async fn before_submission(repository: &Path, commits: &[String]) -> Result<()> {
    for commit in commits {
        if output(repository, &["ls-tree", commit, "--", ".lfsconfig"])
            .await?
            .is_empty()
        {
            continue;
        }
        let config = format!("{commit}:.lfsconfig");
        let endpoint = output(
            repository,
            &["config", "--blob", &config, "--get", "lfs.url"],
        )
        .await?;
        let url = reqwest::Url::parse(&endpoint).context("Ungültige Git-LFS-URL")?;
        ensure!(
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "Git LFS benötigt eine HTTPS-URL ohne eingebettete Zugangsdaten"
        );
        let listed = output(repository, &["lfs", "ls-files", "--long", commit]).await?;
        let mut objects = listed
            .lines()
            .filter_map(|line| line.split_once(' ').map(|(oid, _)| oid))
            .collect::<Vec<_>>();
        ensure!(
            objects.len() == listed.lines().count()
                && objects.iter().all(|oid| {
                    oid.len() == 64 && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
                }),
            "Git LFS hat eine ungültige Objektliste geliefert"
        );
        if objects.is_empty() {
            continue;
        }
        objects.sort_unstable();
        objects.dedup();
        let remote = endpoint.strip_suffix("/info/lfs").unwrap_or(&endpoint);
        let mut stdin = tempfile::tempfile()?;
        stdin.write_all((objects.join("\n") + "\n").as_bytes())?;
        stdin.rewind()?;
        let mut command = git(repository);
        let (stdout, stderr) = factory_platform::process::capture(&mut command)?;
        command
            .args([
                "-c",
                &format!("lfs.url={endpoint}"),
                "-c",
                &format!("lfs.pushurl={endpoint}"),
                "-c",
                &format!("remote.yoloforge-lfs.url={remote}"),
                "lfs",
                "push",
                "--object-id",
                "yoloforge-lfs",
                "--stdin",
            ])
            .stdin(stdin);
        let status = observed_status(command, Duration::from_secs(60 * 60), &stdout, &stderr)
        .await
        .context("Git-LFS-Upload fehlgeschlagen oder Zeitlimit erreicht; Commit wurde nicht eingereicht")?;
        ensure!(
            status.success(),
            "Git-LFS-Upload fehlgeschlagen; Schreibzugriff und LFS-Objekte prüfen. Commit wurde nicht eingereicht"
        );
    }
    Ok(())
}
