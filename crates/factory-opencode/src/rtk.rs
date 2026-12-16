//! Required, checksum-pinned RTK OSS; never adopt an arbitrary PATH executable.
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::{Path, PathBuf}, time::Duration};

#[derive(Deserialize)]
struct Manifest { version: String, targets: BTreeMap<String, Artifact> }
#[derive(Deserialize)]
struct Artifact { asset: String, archive_sha256: String, binary_sha256: String }

fn manifest() -> Manifest {
    serde_json::from_str(include_str!("../rtk-distribution.json")).expect("bundled RTK manifest")
}

fn verify(path: &Path, digest: &str, private: bool) -> Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    ensure!(metadata.is_file() && metadata.len() <= 64 * 1024 * 1024
        && factory_platform::is_executable(path), "Invalid RTK executable: {}", path.display());
    if private { factory_platform::ensure_private(path)?; }
    ensure!(format!("{:x}", Sha256::digest(fs::read(path)?)) == digest,
        "RTK binary checksum differs from the Factory pin: {}", path.display());
    Ok(())
}

pub async fn binary(root: &Path) -> Result<PathBuf> {
    let manifest = manifest();
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let artifact = manifest.targets.get(&platform).context("RTK: unsupported Factory platform")?;
    if let Some(path) = std::env::var_os("FACTORY_RTK_BIN") {
        let path = PathBuf::from(path);
        ensure!(path.is_absolute(), "FACTORY_RTK_BIN must be absolute");
        verify(&path, &artifact.binary_sha256, false)?;
        return Ok(path);
    }
    let directory = root.join(format!("rtk-{}-{platform}", manifest.version));
    factory_platform::private_dir(&directory)?;
    let target = directory.join(if cfg!(windows) { "rtk.exe" } else { "rtk" });
    match fs::symlink_metadata(&target) {
        Ok(_) => { verify(&target, &artifact.binary_sha256, true)?; return Ok(target); }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    eprintln!("Installing required RTK OSS {} ({platform})", manifest.version);
    let client = reqwest::Client::builder().https_only(true)
        .connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(120)).build()?;
    let mut response = client.get(format!("https://github.com/rtk-ai/rtk/releases/download/v{}/{}",
        manifest.version, artifact.asset)).send().await?.error_for_status()?;
    let mut archive = tempfile::NamedTempFile::new_in(&directory)?;
    let mut digest = Sha256::new();
    let mut length = 0;
    while let Some(chunk) = response.chunk().await? {
        length += chunk.len();
        ensure!(length <= 64 * 1024 * 1024, "RTK archive exceeds download budget");
        digest.update(&chunk);
        archive.write_all(&chunk)?;
    }
    ensure!(format!("{:x}", digest.finalize()) == artifact.archive_sha256,
        "RTK archive checksum differs from the Factory pin");
    let expected = artifact.binary_sha256.clone();
    tokio::task::spawn_blocking(move || -> Result<PathBuf> {
        let mut staged = tempfile::Builder::new().suffix(if cfg!(windows) { ".exe" } else { "" })
            .tempfile_in(&directory)?;
        extract(&archive, &mut staged)?;
        factory_platform::set_private_executable(staged.path())?;
        verify(staged.path(), &expected, true)?;
        staged.as_file().sync_all()?;
        staged.persist(&target)?;
        factory_platform::sync_dir(&directory)?;
        Ok(target)
    }).await.context("RTK installation interrupted")?
}

fn extract(archive: &tempfile::NamedTempFile, output: &mut impl Write) -> Result<()> {
    #[cfg(windows)]
    {
        // Windows ships bsdtar, which reads ZIP without running archive scripts.
        let result = std::process::Command::new("tar").args(["-xOf"])
            .arg(archive.path()).arg("rtk.exe").output()?;
        ensure!(result.status.success() && result.stdout.len() <= 64 * 1024 * 1024,
            "Cannot read pinned RTK ZIP; Windows tar is required");
        output.write_all(&result.stdout)?;
    }
    #[cfg(not(windows))]
    {
        let mut input = tar::Archive::new(flate2::read::GzDecoder::new(archive.reopen()?));
        let mut found = false;
        for entry in input.entries()? {
            let mut entry = entry?;
            if entry.path()?.as_ref() != Path::new("rtk") { continue; }
            ensure!(!found && entry.header().entry_type().is_file() && entry.size() <= 64 * 1024 * 1024,
                "Invalid RTK archive member");
            std::io::copy(&mut entry, output)?;
            found = true;
        }
        ensure!(found, "RTK executable missing in archive");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_cover_every_supported_factory_platform() {
        let pins = manifest();
        assert_eq!(pins.targets.len(), 5);
        for key in ["linux-x86_64", "linux-aarch64", "macos-x86_64", "macos-aarch64", "windows-x86_64"] {
            let pin = &pins.targets[key];
            assert!(pin.asset.starts_with("rtk-oss-"));
            for digest in [&pin.archive_sha256, &pin.binary_sha256] {
                assert_eq!(digest.len(), 64);
                assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
            }
        }
    }

    #[test]
    fn modified_cached_binary_is_rejected_without_downloading_or_running_it() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join(if cfg!(windows) { "rtk.exe" } else { "rtk" });
        fs::write(&file, b"fixture").unwrap();
        factory_platform::set_private_executable(&file).unwrap();
        let digest = format!("{:x}", Sha256::digest(b"fixture"));
        verify(&file, &digest, true).unwrap();
        fs::write(&file, b"changed").unwrap();
        assert!(verify(&file, &digest, true).is_err());
    }

    #[tokio::test]
    #[ignore = "downloads the pinned RTK OSS artifact; no services or database"]
    async fn downloads_verified_rtk_and_reuses_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = binary(directory.path()).await.unwrap();
        let result = tokio::process::Command::new(&path).arg("--version").output().await.unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), format!("rtk {}", manifest().version));
        let hook = tokio::process::Command::new(&path).args(["hook", "opencode", "git status"])
            .current_dir(directory.path()).env("HOME", directory.path())
            .env("XDG_CONFIG_HOME", directory.path()).output().await.unwrap();
        assert!(hook.status.success(), "{}", String::from_utf8_lossy(&hook.stderr));
        let answer: serde_json::Value = serde_json::from_slice(&hook.stdout).unwrap();
        assert_eq!(answer["command"], "rtk git status");
        assert_eq!(binary(directory.path()).await.unwrap(), path);
    }
}
