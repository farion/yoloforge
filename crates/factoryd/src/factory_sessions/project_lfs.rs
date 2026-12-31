use super::{git, store_error};
use anyhow::{ensure, Context, Result};
use factory_core::ProjectId;
use factoryd::store::Store;
use std::{path::Path, process::Stdio};

// Git calls this only in the prefetched subprocess. The token is not in the
// command line, repository configuration, command journal or agent environment.
const HELPER: &str = r#"!f() {
    test "$1" = get || exit 0
    protocol= host= path=
    while IFS= read -r line && test -n "$line"; do
        case "$line" in
            protocol=*) protocol=${line#protocol=} ;;
            host=*) host=${line#host=} ;;
            path=*) path=${line#path=} ;;
        esac
    done
    test "$protocol" = https && test "$host" = "$YOLO_LFS_HOST" || exit 0
    case "$path" in
        "$YOLO_LFS_PATH"|"$YOLO_LFS_PATH/info/lfs") ;;
        *) exit 0 ;;
    esac
    printf 'username=%s\npassword=%s\n' "$YOLO_LFS_USER" "$YOLO_LFS_TOKEN"
}; f"#;

#[cfg(all(test, unix))]
#[path = "../../tests/unit/project_lfs.rs"]
mod tests;

pub(super) fn prefetch(
    store: &Store,
    project: ProjectId,
    repo: &Path,
    revision: &str,
) -> Result<()> {
    if git(repo, &["ls-tree", revision, "--", ".lfsconfig"])?.is_empty() {
        return Ok(());
    }
    let Some((username, token)) = store
        .project_lfs_credentials(project)
        .map_err(store_error)?
    else {
        return Ok(());
    };
    let blob = format!("{revision}:.lfsconfig");
    let endpoint = git(repo, &["config", "--blob", &blob, "--get", "lfs.url"])?;
    let url = reqwest::Url::parse(&endpoint).context("Invalid project Git LFS URL")?;
    let host = url.host_str().context("Git LFS URL has no host")?;
    let trusted = std::env::var("FACTORY_GIT_LFS_HOST").unwrap_or_default();
    ensure!(
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path().ends_with("/info/lfs")
            && host == trusted,
        "Project Git LFS URL does not match the Factory's trusted HTTPS LFS host"
    );
    let remote = endpoint
        .strip_suffix("/info/lfs")
        .context("Invalid Git LFS URL")?;
    let status = factory_platform::background_command("git")
        .current_dir(repo)
        .args([
            "-c",
            "credential.helper=",
            "-c",
            &format!("credential.helper={HELPER}"),
            "-c",
            "credential.useHttpPath=true",
            "-c",
            &format!("lfs.url={endpoint}"),
            "-c",
            &format!("remote.yoloforge-lfs.url={remote}"),
            "lfs",
            "fetch",
            "yoloforge-lfs",
            revision,
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env_remove("GIT_ASKPASS")
        .env("YOLO_LFS_HOST", host)
        .env(
            "YOLO_LFS_PATH",
            url.path()
                .trim_start_matches('/')
                .strip_suffix("/info/lfs")
                .context("Invalid Git LFS URL path")?,
        )
        .env("YOLO_LFS_USER", username)
        .env("YOLO_LFS_TOKEN", token)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Could not start Git LFS")?;
    ensure!(status.success(), "Git LFS download failed for the configured Forgejo repository; check the project credentials and LFS endpoint");
    Ok(())
}
