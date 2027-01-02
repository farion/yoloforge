use super::*;

pub(super) fn configure_claude_agent(
    config: &mut Value,
    directory: Option<&Path>,
    local: bool,
) -> Result<()> {
    use factory_protocol::models::CLAUDE_AGENT_ACCESS;
    ensure!(
        directory.is_none_or(|path| local && path.is_absolute()),
        "Claude Agent requires an absolute config directory on a local Runner"
    );
    let config = config
        .as_object_mut()
        .context("OpenCode config must be an object")?;
    let rules = config
        .entry("policies")
        .or_insert_with(|| serde_json::json!([]))
        .as_array_mut()
        .context("Runner policies must be an array")?;
    let effect = if directory.is_some() { "allow" } else { "deny" };
    for action in ["provider.use", "integration.connect", "integration.use"] {
        let resource = if action == "integration.use" {
            "claude-agent#*"
        } else {
            CLAUDE_AGENT_ACCESS
        };
        rules.push(serde_json::json!({"action":action,"resource":resource,"effect":effect}));
    }
    if let Some(directory) = directory {
        config
            .entry("providers")
            .or_insert_with(|| serde_json::json!({}))
            .as_object_mut()
            .context("Runner providers must be an object")?
            .insert(
                CLAUDE_AGENT_ACCESS.into(),
                serde_json::json!({"settings":{"configDir":directory}}),
            );
    }
    Ok(())
}

pub(super) async fn write_config(
    settings: &Settings,
    output: &Path,
    factory_url: &str,
    local: bool,
    rtk: &Path,
    no_intents: bool,
) -> Result<()> {
    ensure!(
        settings
            .config
            .as_ref()
            .is_none_or(|path| path.is_absolute()),
        "Runner-Konfiguration muss ein absoluter Pfad sein"
    );
    let raw = settings
        .config
        .as_ref()
        .map(fs::read)
        .transpose()?
        .unwrap_or_else(|| b"{}".to_vec());
    let mut content = parse_jsonc(&raw).context("Ungültige Runner-OpenCode-Konfiguration")?;
    if let Some(key_file) = &settings.model_key_file {
        ensure!(
            key_file.is_absolute(),
            "Model key file path must be absolute"
        );
        add_gateway_config(factory_url, key_file, &mut content).await?;
        let key = fs::read_to_string(key_file)?;
        factory_opencode::native_access::configure_client(
            &mut content,
            output.parent().context("Missing configuration directory")?,
            factory_url,
            key.trim_end_matches(['\n', '\r']),
        )?;
    }
    configure_claude_agent(
        &mut content,
        settings.claude_agent_config_dir.as_deref(),
        local,
    )?;
    let plugin = owned_dir(
        &output
            .parent()
            .context("Missing configuration directory")?
            .join("yoloforge-direct-intents"),
    )?;
    owned_dir(&plugin.join("knowledge-grants"))?;
    owned_dir(&plugin.join("values-grants"))?;
    let script = direct_intent_plugin(no_intents);
    for (name, bytes) in [
        (
            "package.json",
            br#"{"name":"yoloforge-direct-intents","type":"module","exports":"./index.js"}"#
                .as_slice(),
        ),
        ("index.js", script.as_bytes()),
        (
            "project-knowledge.js",
            factory_opencode::PROJECT_KNOWLEDGE_PLUGIN,
        ),
    ] {
        let file = plugin.join(name);
        if !fs::read(&file).is_ok_and(|content| content == bytes) {
            replace_private(&file, bytes)?;
        }
    }
    if content["plugins"].is_null() {
        content["plugins"] = serde_json::json!([]);
    }
    content["plugins"]
        .as_array_mut()
        .context("Managed OpenCode plugins must be an array")?
        .push(serde_json::json!(plugin));
    let cache_plugin = owned_dir(
        &output
            .parent()
            .context("Missing configuration directory")?
            .join("yoloforge-build-cache"),
    )?;
    owned_dir(&cache_plugin.join("worktrees"))?;
    for (name, bytes) in [
        (
            "package.json",
            br#"{"name":"yoloforge-build-cache","type":"module","exports":"./index.js"}"#
                .as_slice(),
        ),
        ("index.js", include_bytes!("../build_cache.js").as_slice()),
    ] {
        let file = cache_plugin.join(name);
        if !fs::read(&file).is_ok_and(|content| content == bytes) {
            replace_private(&file, bytes)?;
        }
    }
    content["plugins"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!(cache_plugin));
    factory_opencode::token_saving::configure_runner(
        &mut content,
        output.parent().context("Missing configuration directory")?,
        rtk,
    )?;
    let content = serde_json::to_vec(&content)?;
    if fs::read(output).is_ok_and(|existing| existing == content) {
        return Ok(());
    }
    replace_private(output, &content)
}

fn build_cache_base(root: &Path, runner: factory_core::RunnerId) -> &Path {
    // Desktop runners already have a private UUID directory. Keep the cache
    // beside even legacy workspaces there, outside any Git checkout.
    root.parent()
        .filter(|parent| {
            parent.file_name() == Some(std::ffi::OsStr::new(&runner.to_string()))
                && (root.ends_with("w") || root.ends_with(format!("workspaces-{runner}")))
        })
        .unwrap_or(root)
}

pub(crate) fn build_cache_root(root: &Path, runner: factory_core::RunnerId) -> PathBuf {
    crate::paths::group(build_cache_base(root, runner), ".build-cache")
}

pub(super) fn build_cache_path(
    root: &Path,
    runner: factory_core::RunnerId,
    project: factory_core::ProjectId,
) -> Result<PathBuf> {
    let base = build_cache_base(root, runner);
    let key = Sha256::digest(format!("{runner}/{project}").as_bytes());
    Ok(build_cache_root(root, runner).join(crate::paths::name(base, &format!("{key:x}")[..32])?))
}

pub(crate) fn register_build_cache(
    args: &crate::Args,
    project: factory_core::ProjectId,
    worktree: &Path,
) -> Result<()> {
    if args.managed_opencode.is_none() {
        return Ok(());
    }
    let root = args
        .workspace_root
        .as_deref()
        .context("Missing runner workspace root")?;
    let path = build_cache_path(root, args.id, project)?;
    owned_dir(path.parent().context("Missing cache parent")?)?;
    let cache = owned_dir(&path)?;
    let registration = args
        .opencode_registration
        .as_deref()
        .context("Missing managed OpenCode registration")?;
    let entries = registration
        .parent()
        .context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-build-cache/worktrees");
    let worktree = worktree.canonicalize()?;
    let scratch = crate::worktree_cleanup::scratch_path(&worktree)?;
    let parent = scratch
        .parent()
        .context("Missing temporary directory parent")?;
    ensure!(
        owned_dir(parent)? == parent && owned_dir(&scratch)? == scratch,
        "Invalid Intent temporary directory"
    );
    let worktree = crate::workspace::git_path(&worktree)?;
    let key = format!("{:x}", Sha256::digest(worktree.as_bytes()));
    let file = entries.join(format!("{key}.json"));
    let bytes = serde_json::to_vec(
        &serde_json::json!({"worktree": worktree, "cache": crate::workspace::git_path(&cache)?,
            "scratch": crate::workspace::git_path(&scratch)?}),
    )?;
    if fs::read(&file).ok().as_deref() != Some(&bytes) {
        replace_private(&file, &bytes)?;
    }
    Ok(())
}

pub(super) fn direct_intent_plugin(no_intents: bool) -> String {
    // JSON string literals keep prompt edits from changing the JavaScript code.
    let handoff = serde_json::json!(factory_core::embedded_prompt!(
        "shared/factory-handoff-tool.md"
    ));
    let handoff_action = serde_json::json!(factory_core::FACTORY_HANDOFF_ACTION);
    let direct_system =
        serde_json::json!(factory_core::embedded_prompt!("shared/direct-system.md"));
    let factory_context = serde_json::json!(factory_core::prompts::FACTORY_CONTEXT_SYSTEM);
    let build_guidance = serde_json::json!(if no_intents {
        factory_core::embedded_prompt!("shared/no-intents-chat.md")
    } else {
        ""
    });
    let source = include_str!("../direct_intent_tool.js");
    format!("const FACTORY_HANDOFF_DESCRIPTION = {handoff}\nconst FACTORY_HANDOFF_ACTION = {handoff_action}\nconst FACTORY_DIRECT_SYSTEM = {direct_system}\nconst FACTORY_CONTEXT_SYSTEM = {factory_context}\nconst FACTORY_CHAT_BUILD_GUIDANCE = {build_guidance}\n\n{source}")
}

pub(crate) async fn sync_project_knowledge(
    args: &crate::Args,
    factory: &factory_protocol::client::FactoryClient,
    registration: factory_core::RegistrationId,
    command: &factory_core::RunnerCommand,
) -> Result<()> {
    let registration_path = args
        .opencode_registration
        .as_deref()
        .context("Missing managed OpenCode registration")?;
    let dir = registration_path
        .parent()
        .context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-direct-intents/knowledge-grants");
    let file = dir.join(format!("{}.json", command.session_id()));
    let command_id = command.id.to_string();
    let registration_id = registration.to_string();
    let current = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if current.is_some_and(|v| v["command"] == command_id && v["registration"] == registration_id) {
        return Ok(());
    }
    let grant = match factory
        .project_knowledge_grant(command.runner_id, registration, command.id)
        .await
    {
        Ok(grant) => grant,
        // Mixed-version Runner/Factory: an old Factory has no grant endpoint.
        Err(factory_protocol::client::ClientError::Http { status, .. })
            if status == reqwest::StatusCode::NOT_FOUND =>
        {
            None
        }
        Err(error) => return Err(error.into()),
    };
    let value = match grant {
        Some(grant) => {
            ensure!(
                grant.session_root == command.session_root(),
                "Factory knowledge grant has the wrong session root"
            );
            serde_json::json!({"command":command_id,"registration":registration_id,"token":grant.token,
                "endpoint":format!("{}/project-knowledge-runtime/{}/{}", factory.base_url(), command.runner_id, command.id)})
        }
        None => serde_json::json!({"command":command_id,"registration":registration_id}),
    };
    replace_private(&file, &serde_json::to_vec(&value)?)
}

pub(crate) async fn sync_values_grant(
    args: &crate::Args,
    factory: &factory_protocol::client::FactoryClient,
    registration: factory_core::RegistrationId,
    command: &factory_core::RunnerCommand,
) -> Result<()> {
    let path = args
        .opencode_registration
        .as_deref()
        .context("Missing managed OpenCode registration")?;
    let dir = path
        .parent()
        .context("Missing managed runtime directory")?
        .join("config/opencode/yoloforge-direct-intents/values-grants");
    let file = dir.join(format!("{}.json", command.session_id()));
    let command_id = command.id.to_string();
    let registration_id = registration.to_string();
    let current = fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let analysis = command
        .agent_spec
        .as_ref()
        .is_some_and(|spec| spec.role == factory_protocol::directs::ROLE);
    if current
        .as_ref()
        .is_some_and(|v| cached_values_grant_matches(v, &command_id, &registration_id, analysis))
    {
        return Ok(());
    }
    let grant = match factory
        .values_grant(command.runner_id, registration, command.id)
        .await
    {
        Ok(grant) => grant,
        Err(factory_protocol::client::ClientError::Http { status, .. })
            if status == reqwest::StatusCode::NOT_FOUND =>
        {
            None
        }
        Err(error) => return Err(error.into()),
    };
    let mut value =
        serde_json::json!({"command":command_id,"registration":registration_id,"analysis":false});
    if let Some(grant) = grant {
        ensure!(
            grant.session_root == command.session_root(),
            "Factory values grant has the wrong session root"
        );
        value["token"] = serde_json::json!(grant.token);
        value["publish"] = serde_json::json!(grant.publish);
        value["analysis"] = serde_json::json!(grant.analysis);
        value["endpoint"] = serde_json::json!(format!(
            "{}/values-runtime/{}/{}",
            factory.base_url(),
            command.runner_id,
            command.id
        ));
    }
    replace_private(&file, &serde_json::to_vec(&value)?)
}

pub(super) fn cached_values_grant_matches(
    value: &Value,
    command: &str,
    registration: &str,
    analysis: bool,
) -> bool {
    value["command"] == command
        && value["registration"] == registration
        && value["analysis"].as_bool() == Some(analysis)
        && (!analysis
            || value["token"]
                .as_str()
                .is_some_and(|token| !token.is_empty())
                && value["endpoint"]
                    .as_str()
                    .is_some_and(|endpoint| !endpoint.is_empty()))
}

pub(super) async fn add_gateway_config(
    factory_url: &str,
    key_file: &Path,
    config: &mut Value,
) -> Result<()> {
    use factory_protocol::models::{ModelAccess, OPENCODE_FREE_ACCESS};
    let url = reqwest::Url::parse(factory_url)?;
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")))),
        "Model gateway requires HTTPS or a local tunnel"
    );
    let metadata = fs::symlink_metadata(key_file)?;
    ensure!(
        metadata.is_file() && metadata.len() <= 130,
        "Model gateway key file must be a private regular file (0600)"
    );
    factory_platform::ensure_private(key_file)?;
    let key = fs::read_to_string(key_file)?;
    let key = key.trim_end_matches(['\n', '\r']);
    ensure!(
        (32..=128).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
        "Invalid model gateway key"
    );
    let base = format!("{}/v1/model-gateway", factory_url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(15))
        .build()?;
    let accesses: Vec<ModelAccess> = client
        .get(format!("{base}/catalog"))
        .bearer_auth(key)
        .send()
        .await
        .context("Factory-Modellkatalog nicht erreichbar")?
        .error_for_status()
        .context("Factory-Modellzugang nicht verfügbar")?
        .json()
        .await?;
    validate_config(Path::new("Runner-Konfiguration"), config)?;
    let config = config.as_object_mut().expect("validated config");
    let mut rules = config
        .remove("policies")
        .unwrap_or_else(|| Value::Array(vec![]));
    let rules_list = rules
        .as_array_mut()
        .context("Runner policies must be an array")?;
    rules_list.push(serde_json::json!({"action":"provider.use","resource":"*","effect":"deny"}));
    let mut providers = serde_json::Map::new();
    for access in accesses {
        if access.id == OPENCODE_FREE_ACCESS {
            // Free chat is only supported through OpenCode's signed-out native
            // integration. Do not configure a proxy or a credential for it.
            rules_list.extend([
                serde_json::json!({"action":"provider.use","resource":OPENCODE_FREE_ACCESS,"effect":"allow"}),
                serde_json::json!({"action":"integration.connect","resource":OPENCODE_FREE_ACCESS,"effect":"deny"}),
                serde_json::json!({"action":"integration.use","resource":"opencode#*","effect":"deny"}),
            ]);
            continue;
        }
        ensure!(
            access.id.starts_with("factory-")
                && access
                    .id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "Invalid Factory provider alias"
        );
        if factory_opencode::native_access::integration(&access.id).is_some() {
            rules_list.push(
                serde_json::json!({"action":"provider.use","resource":access.id,"effect":"allow"}),
            );
            let provider = factory_opencode::native_access::provider_for_access(
                &access.id,
                &access.name,
                access.models,
            );
            providers.insert(access.id, provider);
            continue;
        }
        let models = access
            .models
            .into_iter()
            .map(|model| {
                let mut config = serde_json::json!({"capabilities":{"tools":true}});
                if let Some(transport) = access.transports.get(&model) {
                    config["package"] = serde_json::json!(transport.runtime_package());
                }
                (model, config)
            })
            .collect::<serde_json::Map<_, _>>();
        let alias = access.id;
        rules_list
            .push(serde_json::json!({"action":"provider.use","resource":alias,"effect":"allow"}));
        let package = factory_protocol::models::KeyModelProvider::from_access_id(&alias)
            .map_or("@opencode/ai/providers/openai-compatible/responses", |p| {
                p.runtime_package()
            });
        let value = serde_json::json!({
            "name": access.name,
            "package":package,
            "settings":{"baseURL":format!("{base}/{alias}"),"apiKey":key},
            "models":models,
        });
        providers.insert(alias, value);
    }
    config.insert("providers".into(), Value::Object(providers));
    config.insert("policies".into(), rules);
    let permissions = config
        .entry("permissions")
        .or_insert_with(|| serde_json::json!([]));
    if let Some(rules) = permissions.as_array_mut() {
        rules.push(serde_json::json!({"action":"skill","resource":format!("{}*",factory_core::FACTORY_SKILL_PREFIX),"effect":"deny"}));
    }
    Ok(())
}
