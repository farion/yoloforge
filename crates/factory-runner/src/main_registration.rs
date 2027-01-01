async fn opencode_status(path: &Option<PathBuf>) -> OpenCodeStatus {
    let Some(path) = path else {
        return OpenCodeStatus::NotConfigured;
    };
    match OpenCodeClient::from_registration(path) {
        Ok(client) => client.status().await,
        Err(_) => OpenCodeStatus::Unavailable,
    }
}

fn registration_capabilities(managed: bool) -> Vec<String> {
    [
        SESSION_LIFECYCLE_CAPABILITY,
        factory_protocol::runner_diagnostics::CAPABILITY,
        CONTAINER_FREEZE_CAPABILITY,
        RUNTIME_TERMINATION_CAPABILITY,
        CHECKPOINT_CAPABILITY,
        REVIEW_CAPABILITY,
        TARGET_GIT_CAPABILITY,
        MERGER_CAPABILITY,
        PROJECT_SETUP_CAPABILITY,
        TASK_IMAGES_CAPABILITY,
        TASK_FILES_CAPABILITY,
        CONTEXT_PLANNING_CAPABILITY,
        LOCAL_PROJECT_CAPABILITY,
        factory_protocol::project_sync::REPAIR_CAPABILITY,
        factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY,
        INTENT_STATE_CAPABILITY,
        factory_protocol::WORKSPACE_HEALTH_CAPABILITY,
        factory_protocol::settings_values::CAPABILITY,
    ]
    .into_iter()
    .chain(
        managed
            .then_some([
                factory_protocol::directs::CAPABILITY,
                factory_protocol::REPO_SKILLS_CAPABILITY,
                factory_protocol::mcp::LOCAL_MCP_CAPABILITY,
                factory_protocol::mcp::REMOTE_MCP_CAPABILITY,
                factory_protocol::mcp::LOCAL_MCP_PROBE_CAPABILITY,
                factory_protocol::skills::FACTORY_SKILLS_CAPABILITY,
                factory_protocol::project_knowledge::CAPABILITY,
            ])
            .into_iter()
            .flatten(),
    )
    .map(str::to_owned)
    .collect()
}

fn runner_registration_capabilities(
    managed: bool,
    contained: bool,
    no_intents: bool,
) -> Vec<String> {
    let mut capabilities = registration_capabilities(managed);
    capabilities.extend(
        [
            AUTOMATIC_CHECKPOINT_CAPABILITY,
            MERGER_RECOVERY_CAPABILITY,
            REVIEWED_MERGER_CAPABILITY,
            INTENT_RECOVERY_CAPABILITY,
            REVIEWED_PUBLICATION_CAPABILITY,
            factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY,
            factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY,
            factory_protocol::directs::SESSION_OPTIONS_CAPABILITY,
            factory_protocol::SESSION_PROMPT_STEERING_CAPABILITY,
            factory_protocol::SESSION_INTERRUPT_CAPABILITY,
            factory_protocol::SESSION_PROMPT_DELIVERY_CAPABILITY,
        ]
        .map(str::to_owned),
    );
    if !contained {
        capabilities.extend(
            [
                factory_protocol::releases::CAPABILITY,
                factory_protocol::releases::SNAPSHOT_CAPABILITY,
                factory_protocol::project_checks::CAPABILITY,
                factory_protocol::project_checks::START_CAPABILITY,
            ]
            .map(str::to_owned),
        );
    }
    if managed {
        capabilities
            .extend([DRAFT_RESET_CAPABILITY, MERGER_DRAFT_RESET_CAPABILITY].map(str::to_owned));
    }
    capabilities.push(factory_protocol::project_sync::CHECKOUT_VERIFICATION_CAPABILITY.into());
    capabilities.push(factory_protocol::project_sync::RUNNER_CHECKOUT_CAPABILITY.into());
    capabilities.push(factory_protocol::project_sync::CHECKOUT_REPAIR_CAPABILITY.into());
    if no_intents {
        capabilities.push(factory_protocol::NO_INTENTS_CAPABILITY.into());
    }
    capabilities
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/main/support/registration_feature_sets_fit_server_limit_and_keep_publication.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/main/support/no_intents_is_opt_in_and_does_not_remove_chat_tools.rs"
));

fn legacy_registration_capabilities(capabilities: &mut Vec<String>) {
    capabilities.retain(|capability| {
        capability != AUTOMATIC_CHECKPOINT_CAPABILITY
            && capability != factory_protocol::directs::CAPABILITY
            && capability != MERGER_CAPABILITY
            && capability != factory_protocol::project_sync::REPAIR_CAPABILITY
            && capability != factory_protocol::project_sync::CHECKOUT_VERIFICATION_CAPABILITY
            && capability != factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY
            && capability != INTENT_STATE_CAPABILITY
            && capability != factory_protocol::WORKSPACE_HEALTH_CAPABILITY
            && capability != factory_protocol::settings_values::CAPABILITY
            && capability != factory_protocol::project_knowledge::CAPABILITY
            && capability != factory_protocol::runner_diagnostics::CAPABILITY
    });
}

fn fit_registration_to_v018(capabilities: &mut Vec<String>) -> bool {
    if capabilities.len() <= 18 {
        return false;
    }
    // These tools did not exist in 0.1.18. Keep recovery capabilities instead
    // of letting newer feature advertisements exhaust that server's limit.
    capabilities.retain(|capability| {
        capability != factory_protocol::settings_values::CAPABILITY
            && capability != factory_protocol::project_knowledge::CAPABILITY
            && capability != factory_protocol::runner_diagnostics::CAPABILITY
    });
    if capabilities.len() <= 18 {
        return true;
    }
    if let Some(index) = capabilities
        .iter()
        .position(|capability| capability == factory_protocol::WORKSPACE_HEALTH_CAPABILITY)
    {
        capabilities.remove(index);
        if capabilities.len() <= 18 {
            return true;
        }
    }
    if let Some(index) = capabilities
        .iter()
        .position(|capability| capability == INTENT_STATE_CAPABILITY)
    {
        capabilities.remove(index);
        if capabilities.len() <= 18 {
            return true;
        }
    }
    if let Some(index) = capabilities.iter().position(|capability| {
        capability == factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY
    }) {
        capabilities.remove(index);
        if capabilities.len() <= 18 {
            return true;
        }
    }
    if let Some(index) = capabilities
        .iter()
        .position(|capability| capability == factory_protocol::project_sync::REPAIR_CAPABILITY)
    {
        capabilities.remove(index);
        if capabilities.len() <= 18 {
            return true;
        }
    }
    if capabilities.len() != 19 {
        return false;
    }
    let Some(index) = capabilities
        .iter()
        .position(|capability| capability == factory_protocol::directs::CAPABILITY)
    else {
        return false;
    };
    capabilities.remove(index);
    true
}

fn native_runner_boot(args: &Args) -> Option<NativeRunnerBoot> {
    #[cfg(target_os = "linux")]
    {
        use sha2::{Digest, Sha256};
        if !matches!(args.location, Location::Local)
            || args.containment.is_some()
            || args.managed_opencode.is_none()
        {
            return None;
        }
        let machine = std::fs::read_to_string("/etc/machine-id").ok()?;
        let machine = machine.trim();
        if machine.len() != 32 || !machine.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        let boot: InstanceId = boot.trim().parse().ok()?;
        let hash = |value: &str| {
            format!(
                "{:x}",
                Sha256::digest(format!("yoloforge:{}:{value}", args.id))
            )
        };
        Some(NativeRunnerBoot {
            machine: hash(&format!("machine:{machine}")),
            boot: hash(&format!("boot:{boot}")),
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = args;
        None
    }
}
