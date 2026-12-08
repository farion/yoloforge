//! Runner-owned Claude Code sidecar (backends/claude-code, protocol agent-backend-v1).
use std::path::{Path, PathBuf};

pub(crate) const CAPABILITY: &str = factory_protocol::AGENT_BACKEND_CLAUDE_CODE_CAPABILITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum Kind {
    Opencode,
    ClaudeCode,
}

pub(crate) fn runtime_dir(journal: &Path, runner: factory_core::RunnerId) -> PathBuf {
    journal.parent().unwrap_or_else(|| Path::new(".")).join(format!("claude-code-{runner}"))
}

pub(crate) fn registration(journal: &Path, runner: factory_core::RunnerId) -> PathBuf {
    runtime_dir(journal, runner).join("registration.json")
}

/// The sidecar neither queues nor steers inbox prompts natively; advertise it so the Factory can tell backends apart.
pub(crate) fn adjust_capabilities(capabilities: &mut Vec<String>) {
    capabilities.retain(|c| c != factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY
        && c != factory_protocol::SESSION_PROMPT_STEERING_CAPABILITY);
    capabilities.push(CAPABILITY.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_registration_drops_queue_and_steering_and_names_the_backend() {
        let mut capabilities = vec![
            factory_protocol::SESSION_PROMPT_QUEUE_CAPABILITY.to_string(),
            factory_protocol::SESSION_PROMPT_STEERING_CAPABILITY.to_string(),
            "review".to_string(),
        ];
        adjust_capabilities(&mut capabilities);
        assert_eq!(capabilities, ["review", CAPABILITY]);
        assert!(CAPABILITY.len() <= 80);
    }
}
