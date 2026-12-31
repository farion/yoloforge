use super::*;

#[test]
fn pins_cover_every_supported_factory_platform() {
    let pins = manifest();
    assert_eq!(pins.targets.len(), 5);
    for key in [
        "linux-x86_64",
        "linux-aarch64",
        "macos-x86_64",
        "macos-aarch64",
        "windows-x86_64",
    ] {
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
    let file = directory
        .path()
        .join(if cfg!(windows) { "rtk.exe" } else { "rtk" });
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
    let result = tokio::process::Command::new(&path)
        .arg("--version")
        .output()
        .await
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).trim(),
        format!("rtk {}", manifest().version)
    );
    let hook = tokio::process::Command::new(&path)
        .args(["hook", "opencode", "git status"])
        .current_dir(directory.path())
        .env("HOME", directory.path())
        .env("XDG_CONFIG_HOME", directory.path())
        .output()
        .await
        .unwrap();
    assert!(
        hook.status.success(),
        "{}",
        String::from_utf8_lossy(&hook.stderr)
    );
    let answer: serde_json::Value = serde_json::from_slice(&hook.stdout).unwrap();
    assert_eq!(answer["command"], "rtk git status");
    assert_eq!(binary(directory.path()).await.unwrap(), path);
}
