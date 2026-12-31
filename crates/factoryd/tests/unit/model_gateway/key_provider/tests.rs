use super::*;

#[tokio::test]
async fn custom_local_urls_are_used_for_discovery_without_environment_overrides() {
    use axum::{
        routing::{get, post},
        Router,
    };
    let router = Router::new()
        .route("/proxy/v1/models", get(|headers: HeaderMap| async move {
            assert_eq!(headers[header::AUTHORIZATION], "Bearer test-litellm-key");
            Json(json!({"data":[{"id":"test-deployment"}]}))
        }))
        .route("/api/tags", get(|headers: HeaderMap| async move {
            assert!(!headers.contains_key(header::AUTHORIZATION));
            Json(json!({"models":[{"name":"test-coder:latest"},{"name":"plain:latest"}]}))
        }))
        .route("/api/show", post(|Json(body): Json<Value>| async move {
            Json(json!({"capabilities":if body["model"] == "test-coder:latest" { vec!["completion", "tools"] } else { vec!["completion"] }}))
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let gateway = Gateway::managed(
        base.clone(),
        "central-test-password-thirty-two".into(),
        "factory-model-key-at-least-thirty-two".into(),
    )
    .unwrap();
    let lite = KeyCredential {
        key: "test-litellm-key".into(),
        endpoint: normalize_endpoint(&format!("{base}/proxy/v1/")),
        custom: true,
    };
    let ollama = KeyCredential {
        key: String::new(),
        endpoint: normalize_endpoint(&base),
        custom: true,
    };
    assert_eq!(
        discover(&gateway, Provider::LiteLlm, &lite).await.unwrap(),
        ["test-deployment"]
    );
    assert_eq!(
        discover(&gateway, Provider::Ollama, &ollama).await.unwrap(),
        ["test-coder:latest"]
    );
    assert!(!safe_endpoint_ip("169.254.169.254".parse().unwrap(), true));
    assert!(!safe_endpoint_ip(
        "::ffff:169.254.169.254".parse().unwrap(),
        true
    ));
    assert!(!safe_endpoint_ip("8.8.8.8".parse().unwrap(), false));
    assert!(normalize_endpoint("https://user:pass@localhost/").is_none());
    task.abort();
}

#[test]
fn discovers_chat_models_for_each_provider() {
    let gemini = json!({"models":[
        {"name":"models/gemini-4-hydrogen","supportedGenerationMethods":["generateContent"]},
        {"name":"models/gemini-embedding-2","supportedGenerationMethods":["embedContent"]},
        {"name":"models/gemini-4-flash-image","supportedGenerationMethods":["generateContent"]}
    ]});
    assert_eq!(model_ids(Provider::Gemini, &gemini), ["gemini-4-hydrogen"]);
    let openrouter = json!({"data":[
        {"id":"anthropic/claude-sonnet","supported_parameters":["tools"],"architecture":{"output_modalities":["text"]}},
        {"id":"google/image","supported_parameters":["tools"],"architecture":{"output_modalities":["image"]}},
        {"id":"other/no-tools","supported_parameters":["temperature"],"architecture":{"output_modalities":["text"]}}
    ]});
    assert_eq!(
        model_ids(Provider::OpenRouter, &openrouter),
        ["anthropic/claude-sonnet"]
    );
    assert_eq!(
        model_ids(
            Provider::Anthropic,
            &json!({"data":[{"id":"claude-sonnet-4"}]})
        ),
        ["claude-sonnet-4"]
    );
    assert_eq!(
        model_ids(
            Provider::LiteLlm,
            &json!({"data":[{"id":"coding / production"}]})
        ),
        ["coding / production"]
    );
    assert_eq!(
        model_ids(Provider::Ollama, &json!({"models":[{"name":"qwen3:8b"}]})),
        ["qwen3:8b"]
    );
}

#[test]
fn reserves_provider_aliases_and_accepts_keyless_ollama_only() {
    for provider in Provider::ALL {
        assert_eq!(
            Provider::from_access_id(&provider.new_access_id()),
            Some(provider)
        );
        assert!(valid_key(provider, "test-key"));
        assert!(!valid_key(provider, "key\nvalue"));
        assert_eq!(valid_key(provider, ""), provider == Provider::Ollama);
    }
    assert_eq!(Provider::from_access_id("factory-openai-work"), None);
    assert_eq!(
        Provider::from_access_id("factory-google-not-a-generated-id"),
        None
    );
}

#[test]
fn litellm_rejects_upstream_overrides_from_runners() {
    let mut body = json!({"model":"coding","messages":[],"tools":[],"stream":true});
    assert!(is_litellm_chat_request(&body));
    for key in [
        "api_base",
        "api_key",
        "fallbacks",
        "extra_headers",
        "custom_llm_provider",
    ] {
        body[key] = json!("override");
        assert!(!is_litellm_chat_request(&body));
        body.as_object_mut().unwrap().remove(key);
    }
}
#[test]
fn opencode_console_lists_only_paid_tool_capable_chat_models_by_price() {
    let model = |id, kind, tools, input, output| {
        json!({
            "id":id,"type":kind,"capabilities":{"tools":{"supported":tools}},
            "cost":{"text":{"input":{"price":input},"output":{"price":output}}}
        })
    };
    let payload = json!({
        "opencode":{"models":{
            "a-expensive":model("a-expensive","chat",true,10.0,20.0),
            "z-cheap":model("z-cheap","chat",true,0.1,0.2),
            "big-pickle":model("big-pickle","chat",true,0.0,0.0),
            "decision":model("decision","decision",true,0.1,0.2),
            "no-tools":model("no-tools","chat",false,0.1,0.2),
            "other-id":model("upstream-id","chat",true,0.1,0.2),
            "unpriced":{"id":"unpriced","type":"chat","capabilities":{"tools":{"supported":true}}}
        }},
        "opencode-go":{"models":{"subscriber":model("subscriber","chat",true,0.1,0.2)}}
    });
    assert_eq!(
        model_ids(Provider::OpenCodeConsole, &payload),
        ["z-cheap", "a-expensive"]
    );
}
