use super::*;

#[test]
fn docker_and_native_distribution_use_the_same_pin() {
    let installer = include_str!("../../../../../deploy/install-opencode.sh");
    assert!(installer
        .lines()
        .any(|line| line == format!("version={VERSION}")));
    if let Ok((arch, checksum)) = artifact() {
        if let Some(arch) = arch.strip_prefix("linux-") {
            assert!(installer.contains(&format!("arch={arch}; checksum={checksum}")));
        }
    }
}

#[tokio::test]
#[ignore = "downloads the pinned OpenCode package from npm"]
async fn downloads_verified_binary_and_reuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = binary(dir.path(), None).await.unwrap();
    let output = tokio::process::Command::new(&path)
        .arg("--version")
        .output()
        .await
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("opencode v{VERSION}")
    );
    assert_eq!(binary(dir.path(), None).await.unwrap(), path);
}

#[tokio::test]
async fn explicit_binary_and_private_cache_require_no_network() {
    let dir = tempfile::tempdir().unwrap();
    let explicit = dir.path().join("explicit");
    fs::write(&explicit, b"fixture").unwrap();
    assert_eq!(
        binary(dir.path(), Some(&explicit)).await.unwrap(),
        explicit.canonicalize().unwrap()
    );
    assert!(binary(dir.path(), Some(Path::new("opencode")))
        .await
        .is_err());

    let Ok((arch, _)) = artifact() else { return };
    let cache = dir.path().join(format!("distribution-{VERSION}-{arch}"));
    factory_platform::private_dir(&cache).unwrap();
    let target = cache.join(if cfg!(windows) {
        "opencode.exe"
    } else {
        "opencode"
    });
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&explicit, &target).unwrap();
        assert!(binary(dir.path(), None).await.is_err());
        fs::remove_file(&target).unwrap();
    }
    fs::write(&target, b"cached fixture").unwrap();
    factory_platform::set_private_executable(&target).unwrap();
    assert_eq!(binary(dir.path(), None).await.unwrap(), target);
}
