use anyhow::{ensure, Context, Result};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command};

#[cfg(test)]
#[path = "../../../tests/unit/client/lfs_upload.rs"]
mod tests;

fn git(repository: &Path) -> Command {
    let mut command = Command::from(factory_platform::background_command("git"));
    command
        .current_dir(repository)
        .env("GIT_TERMINAL_PROMPT", "0")
        .kill_on_drop(true);
    command
}

async fn output(repository: &Path, args: &[&str]) -> Result<String> {
    let result = tokio::time::timeout(Duration::from_secs(60), git(repository).args(args).output())
        .await
        .context("Zeitlimit beim Ermitteln der LFS-Objekte erreicht")??;
    ensure!(
        result.status.success(),
        "Git konnte die LFS-Konfiguration oder die LFS-Objekte des Commits nicht lesen"
    );
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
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
        let mut child = git(repository)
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
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Git LFS konnte für den Upload nicht gestartet werden")?;
        let mut stdin = child.stdin.take().context("Git-LFS-Eingabe fehlt")?;
        let status = tokio::time::timeout(Duration::from_secs(60 * 60), async {
            stdin
                .write_all((objects.join("\n") + "\n").as_bytes())
                .await?;
            drop(stdin);
            child.wait().await
        })
        .await
        .context("Git-LFS-Upload hat das Zeitlimit erreicht; Commit wurde nicht eingereicht")??;
        ensure!(
            status.success(),
            "Git-LFS-Upload fehlgeschlagen; Schreibzugriff und LFS-Objekte prüfen. Commit wurde nicht eingereicht"
        );
    }
    Ok(())
}
