//! Shared, private token-saving plugin for managed Runner and Merger runtimes.
use anyhow::{Context, Result};
use serde_json::Value;
use std::{fs, io::Write, path::Path};

pub fn configure(config: &mut Value, directory: &Path, rtk: Option<&Path>) -> Result<()> {
    let plugins = config.as_object_mut().context("OpenCode configuration must be an object")?
        .entry("plugins").or_insert_with(|| serde_json::json!([]))
        .as_array_mut().context("OpenCode plugins must be an array")?;
    let plugin = directory.join("yoloforge-token-saving");
    factory_platform::private_dir(&plugin)?;
    let plugin = plugin.canonicalize()?;
    for (name, bytes) in [
        ("package.json", br#"{"name":"yoloforge-token-saving","type":"module","exports":"./index.js"}"#.as_slice()),
        ("index.js", b"import { Plugin } from '@opencode/plugin';\nimport { registerTokenSaving } from './token-saving.js';\nimport { registerTurnSignal } from './turn-signal.js';\nexport default Plugin.define({id:'yoloforge.token-saving',async setup(ctx){await registerTokenSaving(ctx);await registerTurnSignal(ctx);}});\n".as_slice()),
        ("token-saving.js", include_bytes!("token_saving.js").as_slice()),
        ("turn-signal.js", include_bytes!("turn_signal.js").as_slice()),
        ("CAVEMAN.md", include_bytes!("../caveman/SKILL.md").as_slice()),
        ("NOTICE", include_bytes!("../caveman/NOTICE").as_slice()),
        ("LICENSE", include_bytes!("../caveman/LICENSE").as_slice()),
    ] {
        let file = plugin.join(name);
        if fs::read(&file).is_ok_and(|content| content == bytes) { continue; }
        let mut staged = tempfile::NamedTempFile::new_in(&plugin)?;
        factory_platform::private_file(staged.path())?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        staged.persist(file)?;
    }
    factory_platform::sync_dir(&plugin)?;
    // Options also reach an adopted server whose environment predates RTK.
    let entry = serde_json::json!({"package":plugin,"options":{"rtk":rtk}});
    if !plugins.contains(&entry) { plugins.push(entry); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caveman_matches_the_pinned_unmodified_upstream_skill() {
        use sha2::{Digest, Sha256};
        assert_eq!(format!("{:x}", Sha256::digest(include_bytes!("../caveman/SKILL.md"))),
            "415d43518f2b1a9498c15a445d4657117b129ee5e81b19454ce348439cc6672b");
    }

    #[test]
    fn configuration_preserves_options_and_registers_one_private_plugin() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = serde_json::json!({"plugins":["existing"],"agents":{"build":{"model":"custom"}}});
        configure(&mut config, directory.path(), Some(Path::new("/private/rtk"))).unwrap();
        let first = config.clone();
        configure(&mut config, directory.path(), Some(Path::new("/private/rtk"))).unwrap();
        assert_eq!(config, first);
        assert_eq!(config["plugins"].as_array().unwrap().len(), 2);
        assert_eq!(config["plugins"][0], "existing");
        assert_eq!(config["plugins"][1]["options"]["rtk"], "/private/rtk");
        assert_eq!(config["agents"]["build"]["model"], "custom");
        assert!(directory.path().join("yoloforge-token-saving/token-saving.js").is_file());
    }

    #[test]
    fn invalid_plugin_settings_are_not_overwritten() {
        let directory = tempfile::tempdir().unwrap();
        let mut config = serde_json::json!({"plugins":"invalid"});
        assert!(configure(&mut config, directory.path(), None).is_err());
        assert_eq!(config["plugins"], "invalid");
    }
}
