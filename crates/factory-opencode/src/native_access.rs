//! Native model transport with a control-plane-only Factory credential broker.
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

pub fn is_chatgpt(id: &str) -> bool {
    id.strip_prefix("factory-openai-").is_some_and(|suffix| {
        suffix
            .parse::<factory_core::RequestId>()
            .is_ok_and(|id| id.to_string() == suffix)
    })
}

pub fn integration(id: &str) -> Option<&'static str> {
    use factory_protocol::models::{is_copilot_access, KeyModelProvider};
    if is_chatgpt(id) {
        return Some("openai");
    }
    if is_copilot_access(id) {
        return Some("github-copilot");
    }
    KeyModelProvider::from_access_id(id)
        .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
        .map(KeyModelProvider::integration)
}

pub fn provider_for_access(
    id: &str,
    name: &str,
    models: impl IntoIterator<Item = String>,
) -> Value {
    let canonical = integration(id).expect("native access");
    let package = match canonical {
        "openai" => "@opencode/ai/providers/openai/responses",
        "google" => "@opencode/ai/providers/google",
        "anthropic" => "@opencode/ai/providers/anthropic",
        "openrouter" => "@opencode/ai/providers/openrouter",
        _ => "@opencode/ai/providers/openai-compatible",
    };
    // Config loading rewrites boolean apiKey to undefined in pinned OpenCode.
    // The native plugin replaces this bootstrap entry using editor.add and
    // apiKey:false before dispatch, without running that legacy rewrite.
    json!({"name":name,"canonical":canonical,"package":package,
        "activation":"enabled",
        "settings":{"apiKey":""},
        "models":models.into_iter().map(|id|(id,json!({}))).collect::<serde_json::Map<_,_>>()})
}

fn plugin(
    config: &mut Value,
    directory: &Path,
    name: &str,
    index: &[u8],
    options: Value,
) -> Result<()> {
    let path = directory.join(name);
    factory_platform::private_dir(&path)?;
    let path = path.canonicalize()?;
    for (name, bytes) in [
        (
            "package.json",
            json!({"name":name,"type":"module","exports":"./index.js"})
                .to_string()
                .into_bytes(),
        ),
        ("index.js", index.to_vec()),
    ] {
        let target = path.join(name);
        if fs::read(&target).is_ok_and(|old| old == bytes) {
            continue;
        }
        let mut file = tempfile::NamedTempFile::new_in(&path)?;
        factory_platform::private_file(file.path())?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(target)?;
    }
    let entries = config
        .as_object_mut()
        .context("OpenCode configuration must be an object")?
        .entry("plugins")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .context("OpenCode plugins must be an array")?;
    let entry = json!({"package":path,"options":options});
    if !entries.contains(&entry) {
        entries.push(entry);
    }
    Ok(())
}

pub fn configure_client(
    config: &mut Value,
    directory: &Path,
    factory: &str,
    key: &str,
) -> Result<()> {
    let accesses = config["providers"].as_object().into_iter().flatten()
        .filter(|(id,_)| integration(id).is_some())
        .map(|(id,p)| json!({"id":id,"name":p["name"],
            "models":p["models"].as_object().into_iter().flatten().map(|(id,_)|id).collect::<Vec<_>>()}))
        .collect::<Vec<_>>();
    if accesses.is_empty() {
        return Ok(());
    }
    plugin(config,directory,"yoloforge-native-models",
        b"const create = globalThis[Symbol.for('yoloforge.nativeProviderPlugin')];\nif (!create) throw new Error('Factory native provider host is missing');\nexport default create('client');\n",
        json!({"factory":factory,"key":key,"accesses":accesses}))
}

pub fn configure_broker(directory: &Path) -> Result<()> {
    let target = directory.join("opencode.json");
    let mut config: Value = match fs::read(&target) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(error.into()),
    };
    plugin(&mut config,directory,"yoloforge-native-auth",
        b"const create = globalThis[Symbol.for('yoloforge.nativeProviderPlugin')];\nif (!create) throw new Error('Factory native provider host is missing');\nexport default create('broker');\n",
        json!({}))?;
    crate::token_saving::configure(&mut config, directory, None)?;
    let bytes = serde_json::to_vec(&config)?;
    if fs::read(&target).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    factory_platform::private_file(file.path())?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(target)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/native_access/tests.rs"]
mod tests;
