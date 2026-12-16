//! Native model transport with a control-plane-only Factory credential broker.
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

pub fn is_chatgpt(id: &str) -> bool {
    id.strip_prefix("factory-openai-").is_some_and(|suffix|
        suffix.parse::<factory_core::RequestId>().is_ok_and(|id| id.to_string() == suffix))
}

pub fn integration(id: &str) -> Option<&'static str> {
    use factory_protocol::models::{is_copilot_access, KeyModelProvider};
    if is_chatgpt(id) { return Some("openai"); }
    if is_copilot_access(id) { return Some("github-copilot"); }
    KeyModelProvider::from_access_id(id)
        .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
        .map(KeyModelProvider::integration)
}

pub fn provider_for_access(id: &str, name: &str, models: impl IntoIterator<Item = String>) -> Value {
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

fn plugin(config: &mut Value, directory: &Path, name: &str, index: &[u8], options: Value) -> Result<()> {
    let path = directory.join(name);
    factory_platform::private_dir(&path)?;
    let path = path.canonicalize()?;
    for (name, bytes) in [
        ("package.json", json!({"name":name,"type":"module","exports":"./index.js"}).to_string().into_bytes()),
        ("index.js", index.to_vec()),
    ] {
        let target = path.join(name);
        if fs::read(&target).is_ok_and(|old| old == bytes) { continue; }
        let mut file = tempfile::NamedTempFile::new_in(&path)?;
        factory_platform::private_file(file.path())?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist(target)?;
    }
    let entries = config.as_object_mut().context("OpenCode configuration must be an object")?
        .entry("plugins").or_insert_with(|| json!([])).as_array_mut().context("OpenCode plugins must be an array")?;
    let entry = json!({"package":path,"options":options});
    if !entries.contains(&entry) { entries.push(entry); }
    Ok(())
}

pub fn configure_client(config: &mut Value, directory: &Path, factory: &str, key: &str) -> Result<()> {
    let accesses = config["providers"].as_object().into_iter().flatten()
        .filter(|(id,_)| integration(id).is_some())
        .map(|(id,p)| json!({"id":id,"name":p["name"],
            "models":p["models"].as_object().into_iter().flatten().map(|(id,_)|id).collect::<Vec<_>>()}))
        .collect::<Vec<_>>();
    if accesses.is_empty() { return Ok(()); }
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
    crate::token_saving::configure(&mut config,directory,None)?;
    let bytes = serde_json::to_vec(&config)?;
    if fs::read(&target).is_ok_and(|old|old == bytes) { return Ok(()); }
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    factory_platform::private_file(file.path())?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_supported_access_uses_native_identity_without_a_relay_or_fabricated_limits() {
        use factory_protocol::models::{KeyModelProvider, COPILOT_ACCESS_PREFIX};
        let mut accesses = KeyModelProvider::ALL.into_iter()
            .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
            .map(|provider| (provider.new_access_id(),provider.integration()))
            .collect::<Vec<_>>();
        accesses.push((format!("{COPILOT_ACCESS_PREFIX}{}",factory_core::RequestId::new()),"github-copilot"));
        for (id,canonical) in accesses {
            assert_eq!(integration(&id),Some(canonical));
            let config = provider_for_access(&id,"Account",["native-model".into()]);
            assert_eq!(config["canonical"],canonical);
            assert_eq!(config["settings"]["apiKey"],"");
            assert!(config["settings"].get("baseURL").is_none());
            assert_eq!(config["models"]["native-model"],json!({}));
            let directory = tempfile::tempdir().unwrap();
            let mut config = json!({"providers":{id:config}});
            configure_client(&mut config,directory.path(),"https://factory.example","control-key").unwrap();
            assert_eq!(config["plugins"][0]["options"]["accesses"].as_array().unwrap().len(),1);
        }
        assert!(integration(&KeyModelProvider::OpenCodeConsole.new_access_id()).is_none());
        assert!(integration("factory-ollama-invalid").is_none());
        assert!(integration("opencode").is_none());
        assert!(integration("claude-agent").is_none());
    }

    #[test]
    fn native_provider_keeps_catalog_defaults_and_has_no_model_relay() {
        let id = format!("factory-openai-{}",factory_core::RequestId::new());
        assert!(is_chatgpt(&id));
        assert!(!is_chatgpt("factory-openai-invalid"));
        let value = provider_for_access(&id,"ChatGPT",["gpt-6.2-sol".into()]);
        assert_eq!(value["canonical"],"openai");
        assert_eq!(value["package"],"@opencode/ai/providers/openai/responses");
        assert!(value["settings"].get("baseURL").is_none());
        assert_eq!(value["settings"]["apiKey"],"");
        assert_eq!(value["models"]["gpt-6.2-sol"],json!({}));
        let directory = tempfile::tempdir().unwrap();
        let mut config = json!({"providers":{id:value}});
        configure_client(&mut config,directory.path(),"https://factory.example","control-key").unwrap();
        assert_eq!(config["plugins"][0]["options"]["accesses"].as_array().unwrap().len(),1);
        configure_broker(directory.path()).unwrap();
        let first = fs::read(directory.path().join("opencode.json")).unwrap();
        configure_broker(directory.path()).unwrap();
        assert_eq!(fs::read(directory.path().join("opencode.json")).unwrap(),first);
    }
}
