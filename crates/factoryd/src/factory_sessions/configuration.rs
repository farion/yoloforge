use super::*;

pub(super) fn model_configuration(
    profile: &ExecutionProfile,
    api: &str,
    claude: Option<&Path>,
) -> Result<serde_json::Value> {
    let provider = &profile.provider_id;
    if provider == factory_protocol::models::CLAUDE_AGENT_ACCESS {
        let directory = claude
            .context("Claude Agent als Merger: factoryd mit --claude-agent-config-dir starten")?;
        return Ok(
            serde_json::json!({"$schema":"https://opencode.ai/config.json","policies":[
            {"action":"provider.use","resource":"*","effect":"deny"},
            {"action":"provider.use","resource":provider,"effect":"allow"},
            {"action":"integration.connect","resource":provider,"effect":"allow"},
            {"action":"integration.use","resource":"claude-agent#*","effect":"allow"}
        ],"providers":{provider:{"settings":{"configDir":directory}}}}),
        );
    }
    if provider == factory_protocol::models::OPENCODE_FREE_ACCESS {
        return Ok(
            serde_json::json!({"$schema":"https://opencode.ai/config.json","policies":[
                {"action":"provider.use","resource":"*","effect":"deny"},
                {"action":"provider.use","resource":"opencode","effect":"allow"},
                {"action":"integration.connect","resource":"opencode","effect":"deny"},
                {"action":"integration.use","resource":"opencode#*","effect":"deny"}
            ]}),
        );
    }
    ensure!(
        provider.starts_with("factory-")
            && provider
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
        "Merger requires a Factory provider"
    );
    if factory_opencode::native_access::integration(provider).is_some() {
        return Ok(serde_json::json!({
            "$schema":"https://opencode.ai/config.json",
            "providers":{provider:factory_opencode::native_access::provider_for_access(provider,provider,[profile.model_id.clone()])}
        }));
    }
    let package = factory_protocol::models::KeyModelProvider::from_access_id(provider).map_or(
        "@opencode/ai/providers/openai-compatible/responses",
        |provider| provider.runtime_package(),
    );
    // Technical native-service configuration, outside the Git checkout. The
    // credential stays in the existing Factory runtime, never in the checkout.
    Ok(serde_json::json!({
        "$schema":"https://opencode.ai/config.json",
        "providers":{provider:{
            "package":package,
            "settings":{"baseURL":format!("{api}/v1/model-gateway/{provider}"),
                "apiKey":"{env:FACTORY_MODEL_KEY}"},
            "models":{&profile.model_id:{"capabilities":{"tools":true}}}
        }}
    }))
}

pub(super) fn project_knowledge_plugin() -> String {
    let context = serde_json::json!(factory_core::prompts::FACTORY_CONTEXT_SYSTEM);
    format!("import {{ Plugin }} from '@opencode/plugin';\nimport {{ registerFactoryContext, registerProjectKnowledge, registerFactoryValues }} from './project-knowledge.js';\nexport default Plugin.define({{id:'yoloforge.project-knowledge',async setup(ctx){{await registerFactoryContext(ctx,{context});await registerProjectKnowledge(ctx);await registerFactoryValues(ctx);}}}});\n")
}

pub(super) fn configure(
    store: &Store,
    execution: &Execution,
    api: &str,
    claude: Option<&Path>,
    config_directory: &Path,
) -> Result<()> {
    let spec = execution
        .command
        .agent_spec
        .as_ref()
        .context("Merger agent missing")?;
    let mut config = model_configuration(&spec.profile, api, claude)?;
    let parent = execution
        .directory
        .parent()
        .context("Merger config directory missing")?;
    factory_platform::private_dir(parent)?;
    let plugin = parent.join("yoloforge-project-knowledge");
    let grants = plugin.join("knowledge-grants");
    let value_grants = plugin.join("values-grants");
    factory_platform::private_dir(&plugin)?;
    factory_platform::private_dir(&grants)?;
    factory_platform::private_dir(&value_grants)?;
    write_config_file(
        &plugin.join("package.json"),
        br#"{"name":"yoloforge-project-knowledge","type":"module","exports":"./index.js"}"#,
    )?;
    write_config_file(
        &plugin.join("index.js"),
        project_knowledge_plugin().as_bytes(),
    )?;
    write_config_file(
        &plugin.join("project-knowledge.js"),
        factory_opencode::PROJECT_KNOWLEDGE_PLUGIN,
    )?;
    let command = &execution.command;
    let file = grants.join(format!("{}.json", command.session_id()));
    let key = command.id.to_string();
    let current = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current.is_some_and(|value| value["command"] == key) {
        let value = match store
            .factory_merger_knowledge_grant(command.id)
            .map_err(store_error)?
        {
            Some(grant) => {
                ensure!(
                    grant.session_root == command.session_root(),
                    "Merger knowledge session differs"
                );
                serde_json::json!({"command":key,"token":grant.token,
                    "endpoint":format!("{api}/project-knowledge-runtime/{}/{}",command.runner_id,command.id)})
            }
            None => serde_json::json!({"command":key}),
        };
        write_config_file(&file, &serde_json::to_vec(&value)?)?;
    }
    let file = value_grants.join(format!("{}.json", command.session_id()));
    let current = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current
        .is_some_and(|value| value["command"] == key && value["analysis"].as_bool() == Some(false))
    {
        let value = match store
            .factory_merger_value_grant(command.id)
            .map_err(store_error)?
        {
            Some(grant) => {
                ensure!(
                    grant.session_root == command.session_root(),
                    "Merger values session differs"
                );
                serde_json::json!({"command":key,"token":grant.token,"publish":false,"analysis":false,
                    "endpoint":format!("{api}/values-runtime/{}/{}",command.runner_id,command.id)})
            }
            None => serde_json::json!({"command":key,"analysis":false}),
        };
        write_config_file(&file, &serde_json::to_vec(&value)?)?;
    }
    config["plugins"] = serde_json::json!([plugin]);
    factory_opencode::token_saving::configure(&mut config, parent, None)?;
    write_location_config(config_directory, &execution.directory, &config)
}

pub(super) fn write_location_config(
    config_directory: &Path,
    workspace: &Path,
    config: &serde_json::Value,
) -> Result<()> {
    let file =
        factory_opencode::isolated_runtime::location_config_file(config_directory, workspace)?;
    factory_platform::private_dir(
        file.parent()
            .context("Missing location configuration directory")?,
    )?;
    write_config_file(&file, &serde_json::to_vec(&config)?)
}

pub(super) fn write_config_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if std::fs::read(path).is_ok_and(|previous| previous == bytes) {
        return Ok(());
    }
    let parent = path.parent().context("Missing configuration directory")?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    factory_platform::private_file(file.path())?;
    use std::io::Write;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    factory_platform::sync_dir(parent)?;
    Ok(())
}

pub(super) fn orchestrator_directories(
    directory: &Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let parent = directory
        .parent()
        .context("Factory control configuration missing")?;
    // private_dir intentionally creates only one level. Initialize the owned
    // hierarchy in order on first deployment, not just its deepest children.
    factory_platform::private_dir(parent)?;
    factory_platform::private_dir(directory)?;
    let plugin = parent.join("orchestration-tools");
    factory_platform::private_dir(&plugin)?;
    let grants = plugin.join("values-grants");
    factory_platform::private_dir(&grants)?;
    Ok((plugin, grants))
}

pub(super) fn orchestrator_plugin() -> String {
    let context = serde_json::json!(factory_core::prompts::FACTORY_CONTEXT_SYSTEM);
    format!("import {{ Plugin }} from '@opencode/plugin';\nimport {{ registerFactoryContext, registerFactoryValues }} from './project-knowledge.js';\nimport {{ registerOrchestratorTools }} from './orchestrator.js';\nexport default Plugin.define({{id:'yoloforge.orchestrator',async setup(ctx){{await registerFactoryContext(ctx,{context});await registerOrchestratorTools(ctx,registerFactoryValues);}}}});\n")
}

pub(super) fn configure_orchestrator(
    store: &Store,
    execution: &Execution,
    api: &str,
    claude: Option<&Path>,
    config_directory: &Path,
) -> Result<()> {
    let command = &execution.command;
    let agent = command
        .agent_spec
        .as_ref()
        .context("Orchestrator agent missing")?;
    ensure!(
        command.workspace_spec.is_none()
            && agent.local_mcps.is_empty()
            && agent.remote_mcps.is_empty(),
        "Orchestrator must not have a workspace or MCP profile"
    );
    // This empty OpenCode location carries only runtime configuration. It is
    // outside every project repository and is shared by the same model profile.
    let (plugin, grants) = orchestrator_directories(&execution.directory)?;
    write_config_file(
        &plugin.join("package.json"),
        br#"{"name":"yoloforge-orchestration-tools","type":"module","exports":"./index.js"}"#,
    )?;
    write_config_file(&plugin.join("index.js"), orchestrator_plugin().as_bytes())?;
    write_config_file(
        &plugin.join("project-knowledge.js"),
        factory_opencode::PROJECT_KNOWLEDGE_PLUGIN,
    )?;
    write_config_file(
        &plugin.join("orchestrator.js"),
        include_bytes!("../factory_orchestrator_tools.js"),
    )?;
    let file = grants.join(format!("{}.json", command.session_id()));
    let key = command.id.to_string();
    let current = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    if !current.is_some_and(|value| value["command"] == key) {
        let grant = store
            .factory_merger_value_grant(command.id)
            .map_err(store_error)?
            .context("Orchestrator Factory tool grant missing")?;
        ensure!(
            grant.session_root == command.id,
            "Orchestrator tool scope differs"
        );
        write_config_file(
            &file,
            &serde_json::to_vec(&serde_json::json!({
                "command":key,"token":grant.token,"publish":false,"analysis":false,
                "endpoint":format!("{api}/values-runtime/{}/{}",command.runner_id,command.id)
            }))?,
        )?;
    }
    let mut config = model_configuration(&agent.profile, api, claude)?;
    config["plugins"] = serde_json::json!([plugin]);
    write_location_config(config_directory, &execution.directory, &config)
}
