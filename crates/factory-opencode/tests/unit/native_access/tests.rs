use super::*;

#[test]
fn every_supported_access_uses_native_identity_without_a_relay_or_fabricated_limits() {
    use factory_protocol::models::{KeyModelProvider, COPILOT_ACCESS_PREFIX};
    let mut accesses = KeyModelProvider::ALL
        .into_iter()
        .filter(|provider| *provider != KeyModelProvider::OpenCodeConsole)
        .map(|provider| (provider.new_access_id(), provider.integration()))
        .collect::<Vec<_>>();
    accesses.push((
        format!("{COPILOT_ACCESS_PREFIX}{}", factory_core::RequestId::new()),
        "github-copilot",
    ));
    for (id, canonical) in accesses {
        assert_eq!(integration(&id), Some(canonical));
        let config = provider_for_access(&id, "Account", ["native-model".into()]);
        assert_eq!(config["canonical"], canonical);
        assert_eq!(config["settings"]["apiKey"], "");
        assert!(config["settings"].get("baseURL").is_none());
        assert_eq!(config["models"]["native-model"], json!({}));
        let directory = tempfile::tempdir().unwrap();
        let mut config = json!({"providers":{id:config}});
        configure_client(
            &mut config,
            directory.path(),
            "https://factory.example",
            "control-key",
        )
        .unwrap();
        assert_eq!(
            config["plugins"][0]["options"]["accesses"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    assert!(integration(&KeyModelProvider::OpenCodeConsole.new_access_id()).is_none());
    assert!(integration("factory-ollama-invalid").is_none());
    assert!(integration("opencode").is_none());
    assert!(integration("claude-agent").is_none());
}

#[test]
fn native_provider_keeps_catalog_defaults_and_has_no_model_relay() {
    let id = format!("factory-openai-{}", factory_core::RequestId::new());
    assert!(is_chatgpt(&id));
    assert!(!is_chatgpt("factory-openai-invalid"));
    let value = provider_for_access(&id, "ChatGPT", ["gpt-6.2-sol".into()]);
    assert_eq!(value["canonical"], "openai");
    assert_eq!(value["package"], "@opencode/ai/providers/openai/responses");
    assert!(value["settings"].get("baseURL").is_none());
    assert_eq!(value["settings"]["apiKey"], "");
    assert_eq!(value["models"]["gpt-6.2-sol"], json!({}));
    let directory = tempfile::tempdir().unwrap();
    let mut config = json!({"providers":{id:value}});
    configure_client(
        &mut config,
        directory.path(),
        "https://factory.example",
        "control-key",
    )
    .unwrap();
    assert_eq!(
        config["plugins"][0]["options"]["accesses"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    configure_broker(directory.path()).unwrap();
    let first = fs::read(directory.path().join("opencode.json")).unwrap();
    configure_broker(directory.path()).unwrap();
    assert_eq!(
        fs::read(directory.path().join("opencode.json")).unwrap(),
        first
    );
}
