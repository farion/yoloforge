use super::*;

#[test]
fn caveman_matches_the_pinned_unmodified_upstream_skill() {
    use sha2::{Digest, Sha256};
    assert_eq!(
        format!(
            "{:x}",
            Sha256::digest(include_bytes!("../../../caveman/SKILL.md"))
        ),
        "415d43518f2b1a9498c15a445d4657117b129ee5e81b19454ce348439cc6672b"
    );
}

#[test]
fn configuration_preserves_options_and_registers_one_private_plugin() {
    let directory = tempfile::tempdir().unwrap();
    let mut config =
        serde_json::json!({"plugins":["existing"],"agents":{"build":{"model":"custom"}}});
    configure(
        &mut config,
        directory.path(),
        Some(Path::new("/private/rtk")),
    )
    .unwrap();
    let first = config.clone();
    configure(
        &mut config,
        directory.path(),
        Some(Path::new("/private/rtk")),
    )
    .unwrap();
    assert_eq!(config, first);
    assert_eq!(config["plugins"].as_array().unwrap().len(), 2);
    assert_eq!(config["plugins"][0], "existing");
    assert_eq!(config["plugins"][1]["options"]["rtk"], "/private/rtk");
    assert_eq!(config["agents"]["build"]["model"], "custom");
    assert!(directory
        .path()
        .join("yoloforge-token-saving/token-saving.js")
        .is_file());
}

#[test]
fn runner_budget_respects_explicit_compaction_policies() {
    let directory = tempfile::tempdir().unwrap();
    for mut config in [
        serde_json::json!({}),
        serde_json::json!({"compaction":{"auto":false}}),
    ] {
        let explicit = config.get("compaction").cloned();
        configure_runner(&mut config, directory.path(), Path::new("rtk")).unwrap();
        assert_eq!(config.get("compaction"), explicit.as_ref());
        let budget = config["plugins"][0]["options"]["inputBudget"].as_u64();
        assert_eq!(budget, explicit.is_none().then_some(220_000));
    }
}

#[test]
fn invalid_plugin_settings_are_not_overwritten() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = serde_json::json!({"plugins":"invalid"});
    assert!(configure(&mut config, directory.path(), None).is_err());
    assert_eq!(config["plugins"], "invalid");
}
