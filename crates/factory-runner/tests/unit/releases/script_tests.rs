//! Release execution and checkout isolation regressions.
use super::*;

#[test]
fn release_wsl_environment_forwards_only_fresh_values_without_stale_flags() {
    let mut command = std::process::Command::new("bash");
    command
        .env("FACTORY_RELEASE_ID", "release-fixture")
        .env("FACTORY_RELEASE_RUNNER_ID", "runner-fixture")
        .env("FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL", "true")
        .env("FACTORY_RELEASE_RESUME_TAG", "")
        .env(
            "FACTORY_INPUT_ANDROID_PLAY_PUBLISHING",
            "private:\njson/value",
        )
        .env("FACTORY_PROJECT_CACHE", "C:/cache with spaces")
        .env_remove("FACTORY_INPUT_OLD_SECRET")
        .env_remove("FACTORY_RELEASE_OLD_ATTRIBUTE")
        .env_remove("FACTORY_TOKEN")
        .env_remove("BASH_ENV")
        .env_remove("ENV");
    let forwarded = release_wslenv(
        &command,
        "CUSTOM/p:factory_release_id/lp:FACTORY_INPUT_ANDROID_PLAY_PUBLISHING/p:\
         FACTORY_INPUT_OLD_SECRET/u:FACTORY_RELEASE_OLD_ATTRIBUTE:FACTORY_TOKEN:\
         BASH_ENV:ENV::",
    );
    let entries: Vec<_> = forwarded.split(':').collect();
    for expected in [
        "CUSTOM/p",
        "FACTORY_RELEASE_ID/u",
        "FACTORY_RELEASE_RUNNER_ID/u",
        "FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL/u",
        "FACTORY_RELEASE_RESUME_TAG/u",
        "FACTORY_INPUT_ANDROID_PLAY_PUBLISHING/u",
        "FACTORY_PROJECT_CACHE/pu",
    ] {
        assert!(entries.contains(&expected), "{forwarded}");
    }
    assert_eq!(entries.len(), 7, "{forwarded}");
    assert!(!forwarded.contains("private"));
    assert_eq!(command.get_args().count(), 0, "Never put secrets in argv");
}

#[test]
fn release_wsl_environment_also_supports_new_releases_without_inputs_or_cache() {
    let mut command = std::process::Command::new("bash");
    command
        .env("FACTORY_RELEASE_ID", "release")
        .env("FACTORY_RELEASE_RUNNER_ID", "runner");
    assert_eq!(
        release_wslenv(&command, ""),
        "FACTORY_RELEASE_ID/u:FACTORY_RELEASE_RUNNER_ID/u"
    );
    assert_eq!(
        release_wslenv(&std::process::Command::new("bash"), "CUSTOM/p"),
        "CUSTOM/p"
    );
}

#[tokio::test]
async fn release_bash_uses_relative_script_and_preserves_failures() {
    let directory = tempfile::tempdir().unwrap();
    let checkout = directory.path().join("checkout with spaces and 'quotes'");
    std::fs::create_dir(&checkout).unwrap();
    std::fs::write(checkout.join("checkout-marker"), "fixture").unwrap();
    for code in [0, 7] {
        let file = release_script(
            &checkout,
            &format!(
                "test -f checkout-marker || exit 99\n\
             test \"$FACTORY_RELEASE_ID\" = fixture || exit 98\n\
             test \"$FACTORY_RELEASE_RUNNER_ID\" = runner || exit 97\n\
             test \"$FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL\" = true || exit 96\n\
             test \"$FACTORY_INPUT_CHANNEL\" = 'private: value/with spaces' || exit 95\n\
             printf 'release fixture\\n'\nprintf 'diagnostic\\n' >&2\nexit {code}\n"
            ),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_dir(&checkout).unwrap().count(),
            1,
            "Release script must not dirty the checkout"
        );
        let script_path = file.path().to_owned();
        let mut command = release_command(&checkout, &script_path).unwrap();
        command
            .env("FACTORY_RELEASE_ID", "fixture")
            .env("FACTORY_RELEASE_RUNNER_ID", "runner")
            .env("FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL", "true")
            .env("FACTORY_INPUT_CHANNEL", "private: value/with spaces");
        forward_release_environment(&mut command);
        let expected = format!("../{}", script_path.file_name().unwrap().to_str().unwrap());
        assert_eq!(
            command.as_std().get_args().collect::<Vec<_>>(),
            vec![std::ffi::OsStr::new("--"), std::ffi::OsStr::new(&expected)]
        );
        assert_eq!(command.as_std().get_current_dir(), Some(checkout.as_path()));
        let output = command.stdin(Stdio::null()).output().await.unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "Bash stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stdout, b"release fixture\n");
        assert_eq!(output.stderr, b"diagnostic\n");
        drop(file);
        assert!(
            !script_path.exists(),
            "Temporary release script must be removed"
        );
    }
}

#[tokio::test]
async fn release_bash_missing_script_fails_without_executing_checkout_script() {
    let directory = tempfile::tempdir().unwrap();
    let checkout = directory.path().join("checkout");
    std::fs::create_dir(&checkout).unwrap();
    let file = release_script(&checkout, "exit 0\n").unwrap();
    let script_path = file.path().to_owned();
    std::fs::write(checkout.join(script_path.file_name().unwrap()), "exit 0\n").unwrap();
    drop(file);
    let output = release_command(&checkout, &script_path)
        .unwrap()
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
    assert!(!output.stderr.is_empty());
}
