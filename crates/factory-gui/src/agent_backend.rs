//! Display name of a runner's agent backend (docs/agent-backends.md).
use factory_protocol::AGENT_BACKEND_CLAUDE_CODE_CAPABILITY;

pub fn name(capabilities: &[String]) -> &'static str {
    if capabilities.iter().any(|c| c == AGENT_BACKEND_CLAUDE_CODE_CAPABILITY) { "Claude Code" } else { "OpenCode" }
}

/// Status texts keep their translated OpenCode wording; only the product name follows the backend.
pub fn relabel(text: String, capabilities: &[String]) -> String {
    match name(capabilities) {
        "OpenCode" => text,
        other => text.replace("OpenCode", other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_runners_are_named_by_their_backend() {
        let claude = vec![AGENT_BACKEND_CLAUDE_CODE_CAPABILITY.to_string()];
        assert_eq!(name(&[]), "OpenCode");
        assert_eq!(relabel("OpenCode: bereit".into(), &[]), "OpenCode: bereit");
        assert_eq!(relabel("OpenCode: bereit".into(), &claude), "Claude Code: bereit");
    }
}
