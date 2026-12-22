//! Project-specific scripts selected by the Engineer, executed by the Runner.
use factory_core::*;
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "project-checks-v1";
pub const SCRIPT: &str = ".factory/validate.sh";
pub const RELEASE_REQUEST: &str = "FACTORY_RELEASE_REQUEST:";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationError {
    pub command: CommandId,
    pub error: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PublicationSource {
    pub path: Option<String>,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Observation {
    pub commit: String,
    pub validation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: RequestId,
    pub integration: u64,
    pub project: ProjectId,
    pub commit: String,
    pub state: String,
    pub runner: Option<RunnerId>,
    pub started_ms: u64,
    /// Stable timeline anchor for runs first published in the queue.
    #[serde(default)]
    pub queued_ms: Option<u64>,
    pub finished_ms: Option<u64>,
    pub exit_code: Option<i32>,
    pub log: String,
    pub engineer: Option<CommandId>,
    pub next_action: String,
}

/// A recorded transfer of responsibility, not the current progress of either agent.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Handoff {
    pub sequence: u64,
    pub at_ms: u64,
    pub reason: HandoffReason,
    pub release: Option<RequestId>,
    pub integration: Option<u64>,
}

impl Handoff {
    /// Integration checks and repair transfers belong to the Integrator timeline,
    /// even when older records mention the Engineer.
    pub fn belongs_to_engineer(&self) -> bool {
        self.reason == HandoffReason::EngineerRelease
            && self.release.is_some() && self.integration.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffReason {
    ReleaseFailed,
    EngineerRelease,
    ScriptChanges,
    ScriptConflict,
    ValidationRetry,
    ProductRepair,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: RequestId,
    pub project: ProjectId,
    pub commit: String,
    pub branch: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    /// Byte offset makes retries idempotent, including after a lost response.
    pub offset: u64,
    pub log: String,
    pub exit_code: Option<i32>,
    pub script_error: bool,
    /// Runner/transport interruption, not an exit status from the project script.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
}

impl Update {
    pub fn state(&self) -> Result<&'static str, &'static str> {
        if self.interrupted {
            if self.exit_code.is_some() || self.script_error {
                return Err("An interrupted validation cannot report a script result");
            }
            return Ok("interrupted");
        }
        match self.exit_code {
            None if self.script_error => Err("A script error requires an exit status"),
            None => Ok("running"),
            Some(0) if self.script_error => Err("A successful validation cannot report a script error"),
            Some(0) => Ok("succeeded"),
            Some(_) if self.script_error => Ok("script_error"),
            Some(_) => Ok("failed"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Publish {
    pub command: CommandId,
    pub oid: String,
}

pub fn release_request(text: &str) -> Option<crate::releases::Values> {
    let line = text.lines().find_map(|line| line.strip_prefix(RELEASE_REQUEST))?;
    serde_json::from_str(line).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validation_interruptions_never_fabricate_a_script_exit_status() {
        let interrupted=Update {interrupted:true,..Default::default()};
        assert_eq!(interrupted.state(),Ok("interrupted"));
        for code in [0,1,2,-1] {
            assert!(Update {exit_code:Some(code),..interrupted.clone()}.state().is_err());
        }
        assert!(Update {script_error:true,..interrupted.clone()}.state().is_err());
        assert_eq!(Update::default().state(),Ok("running"));
        assert_eq!(Update {exit_code:Some(0),..Default::default()}.state(),Ok("succeeded"));
        assert_eq!(Update {exit_code:Some(1),..Default::default()}.state(),Ok("failed"));
        assert_eq!(Update {exit_code:Some(2),script_error:true,..Default::default()}.state(),Ok("script_error"));
        let old=serde_json::json!({"offset":0,"log":"","exit_code":null,"script_error":false});
        assert!(!serde_json::from_value::<Update>(old).unwrap().interrupted);
        assert!(serde_json::to_value(Update::default()).unwrap().get("interrupted").is_none());
    }
    #[test]
    fn engineer_owns_only_release_handoffs_without_an_integration() {
        use HandoffReason::*;
        let mut event = Handoff { sequence: 1, at_ms: 10, reason: EngineerRelease,
            release: Some(RequestId::new()), integration: None };
        assert!(event.belongs_to_engineer());
        for reason in [ReleaseFailed, ScriptChanges, ScriptConflict, ValidationRetry, ProductRepair] {
            event.reason = reason;
            assert!(!event.belongs_to_engineer(), "{reason:?}");
        }
        event.reason = EngineerRelease;
        event.integration = Some(1);
        assert!(!event.belongs_to_engineer());
        event.integration = None;
        event.release = None;
        assert!(!event.belongs_to_engineer());
    }

    #[test]
    fn engineer_system_prompt_is_short_and_preserves_its_responsibilities() {
        let instructions=crate::releases::ENGINEER_SYSTEM_PROMPT;
        assert!(instructions.split_whitespace().count() <= 500);
        for rule in ["Factory-Tools", ".factory/validate.sh", ".factory/release.sh",
            ".factory/release.json", "Nutzeränderungen", "Prüfabdeckung", "ausdrücklichen Nutzerauftrag"] {
            assert!(instructions.contains(rule),"missing Engineer responsibility: {rule}");
        }
        assert!(!instructions.contains("Factory context"));
        assert!(!instructions.contains("FACTORY_RELEASE_REQUEST"));
    }

    #[test]
    fn engineer_agent_configuration_does_not_change_other_agents() {
        let mut config=serde_json::json!({"agents":{"build":{"system":"original"}},"plugins":["existing"]});
        crate::releases::configure_engineer_agent(&mut config);
        assert_eq!(config["agents"]["build"]["system"],"original");
        assert_eq!(config["plugins"],serde_json::json!(["existing"]));
        assert_eq!(config["agents"][crate::releases::ENGINEER_AGENT]["system"],
             crate::releases::ENGINEER_SYSTEM_PROMPT);
    }
    #[test]
    fn engineer_chat_allows_small_edits_without_feature_work_or_expensive_execution() {
        let instructions = crate::releases::ENGINEER_SYSTEM_PROMPT;
        for rule in [
            "kleine Dateiänderungen erlaubt",
            "Specs, Dokumentation, Validate-/Release-Skripten",
            "Implementiere keine Features",
            "Starte lokal keine Builds, umfangreichen Tests, Benchmarks",
            "auch nicht zur Prüfung kleiner Änderungen",
            "ressourcenschonende Checks ohne Build",
            "Verwende nur vorhandene Werkzeuge",
            "lade, installiere oder kompiliere keine Dependencies",
            "Auch `cargo check` ist nicht erlaubt",
            "Prüfe Änderungen innerhalb dieser Chat-Grenzen",
        ] {
            assert!(instructions.contains(rule), "missing chat boundary: {rule}");
        }
        assert!(!instructions.contains("Teste Änderungen passend"));
    }
    #[test]
    fn chat_release_requests_require_an_explicit_typed_control_line() {
        assert!(release_request("Please create a release").is_none());
        assert!(release_request("`FACTORY_RELEASE_REQUEST:{}`").is_none());
        assert!(release_request("FACTORY_RELEASE_REQUEST:[]").is_none());
        let value=release_request("Ready\nFACTORY_RELEASE_REQUEST:{\"PUSH\":false}").unwrap();
        assert_eq!(value["PUSH"],false);
    }
}
