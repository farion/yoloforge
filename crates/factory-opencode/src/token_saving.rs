//! Shared, private token-saving plugin for managed Runner and Merger runtimes.
use anyhow::{Context, Result};
use serde_json::Value;
use std::{fs, io::Write, path::Path};

pub fn configure(config: &mut Value, directory: &Path, rtk: Option<&Path>) -> Result<()> {
    install(config, directory, serde_json::json!({"rtk":rtk}))
}

pub fn configure_runner(config: &mut Value, directory: &Path, rtk: &Path) -> Result<()> {
    let mut options = serde_json::json!({"rtk":rtk});
    // Let explicit operator policies take precedence. OpenCode's default
    // 15% buffer starts automatic compaction at about 187k tokens.
    if config.get("compaction").is_none() {
        options["inputBudget"] = serde_json::json!(220_000);
    }
    install(config, directory, options)
}

fn install(config: &mut Value, directory: &Path, options: Value) -> Result<()> {
    let plugins = config
        .as_object_mut()
        .context("OpenCode configuration must be an object")?
        .entry("plugins")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .context("OpenCode plugins must be an array")?;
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
    let entry = serde_json::json!({"package":plugin,"options":options});
    if !plugins.contains(&entry) {
        plugins.push(entry);
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/token_saving/tests.rs"]
mod tests;
