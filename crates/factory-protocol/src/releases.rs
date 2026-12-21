use factory_core::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const CAPABILITY: &str = "project-releases-v1";
pub const SNAPSHOT_CAPABILITY: &str = "project-release-snapshots-v1";
/// Logical checkout resolved by the Runner from its confirmed project cache,
/// never from a personal mirror.
pub const PROJECT_CHECKOUT: &str = "factory:project";
pub const ENGINEER_PROMPT_QUEUE_CAPABILITY: &str = "engineer-prompt-queue-v1";
pub const FACTORY_ENGINEER_CAPABILITY: &str = "factory-owned-engineer-v1";
pub const AGENT_ROLE: &str = "release-agent";
pub const AGENT_WORKSPACE: &str = "factory:release-agent";
pub const AGENT_SESSION_MISSING: &str = "Release Agent session no longer exists; reopening it.";
pub const AGENT_LOCATION_CHANGED: &str = "Release Agent session belongs to another checkout; reopening it in the verified target checkout.";
pub const AGENT_CHECKOUT_UNAVAILABLE: &str = "Release Agent target checkout could not be verified. Check the project’s runner binding and make sure the target branch is checked out there. No prompt was sent.";
pub const CONTINUATION_NOT_SENT: &str =
    "[yoloforge:session-stopped]\nOpenCode continuation stopped before sending the prompt; worktree retained.";
pub const SCRIPT: &str = ".factory/release.sh";
pub const MANIFEST: &str = ".factory/release.json";
pub const LOG_LIMIT: usize = 1024 * 1024;
/// Historical user-message prefix, retained only for old transcripts/recovery.
pub const AGENT_INSTRUCTIONS: &str = factory_core::embedded_prompt!("release/configure.md");
pub const ENGINEER_AGENT: &str = "factory-project-engineer";
pub const ENGINEER_SYSTEM_PROMPT: &str = factory_core::embedded_prompt!("release/system.md");

/// A separate native agent keeps the role out of user messages and leaves
/// Build and all other Factory roles unchanged.
pub fn configure_engineer_agent(config: &mut Value) {
    config["agents"][ENGINEER_AGENT] = serde_json::json!({
        "description":"Project Engineer: Factory-Ablauf, Validate und Release",
        "mode":"primary",
        "system":ENGINEER_SYSTEM_PROMPT
    });
}

/// These exact runner results are emitted only before prompt admission. They
/// cannot be used as native predecessors and have no message archive to await.
/// Do not generalize this to ordinary failures or uncertain prompt delivery.
pub fn unsent_agent_turn(command: &RunnerCommand) -> bool {
    command.state == CommandState::Failed
        && command.agent_spec.as_ref().is_some_and(|spec| spec.role == AGENT_ROLE)
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Failed
                && (agent.summary.starts_with(CONTINUATION_NOT_SENT) || agent.summary == AGENT_CHECKOUT_UNAVAILABLE
                    || workspace_identity_failure(&agent.summary)))
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub runner_selection: bool,
    #[serde(default)]
    pub attributes: Vec<Attribute>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<crate::settings_values::Input>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_publish: Option<GithubStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GithubStep {
    pub token: crate::settings_values::Input,
    pub tag: crate::settings_values::Input,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    pub key: String,
    pub label: String,
    pub kind: AttributeKind,
    #[serde(default)]
    pub required: bool,
    pub default: Option<Value>,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributeKind {
    Checkbox,
    Text,
    Number,
    Choice,
}

impl Attribute {
    fn accepts(&self, value: &Value) -> bool {
        match self.kind {
            AttributeKind::Checkbox => value.is_boolean(),
            AttributeKind::Text => value.as_str().is_some_and(|s| {
                s.len() <= 4096 && !s.contains('\0') && (!self.required || !s.trim().is_empty())
            }),
            AttributeKind::Number => value.is_number(),
            AttributeKind::Choice => value
                .as_str()
                .is_some_and(|s| self.options.iter().any(|o| o == s)),
        }
    }
}

pub type Values = BTreeMap<String, Value>;

impl Manifest {
    pub fn validate(&self) -> Result<(), &'static str> {
        use crate::settings_values::{valid_key, Kind};
        let mut input_keys = BTreeSet::new();
        if self.inputs.len() > 32 || self.inputs.iter().any(|input| {
            !valid_key(&input.key) || !input_keys.insert(&input.key)
        }) {
            return Err("Release script inputs must use unique value or secret keys");
        }
        if self.github_publish.as_ref().is_some_and(|step| {
            step.token.kind != Kind::Secret || step.tag.kind != Kind::Value || step.token.key == step.tag.key
                || !valid_key(&step.token.key) || !valid_key(&step.tag.key)
        }) {
            return Err("GitHub publishing requires a secret token key and a normal tag key");
        }
        let mut keys = BTreeSet::new();
        let label_ok =
            |s: &str| !s.trim().is_empty() && s.len() <= 160 && !s.chars().any(char::is_control);
        if self.attributes.len() > 32
            || self.attributes.iter().any(|a| {
                !a.key.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
                    || a.key.len() > 48
                    || matches!(a.key.as_str(), "ID" | "RUNNER_ID")
                    || !a
                        .key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
                    || !keys.insert(&a.key)
                    || !label_ok(&a.label)
                    || if a.kind == AttributeKind::Choice {
                        let mut choices = BTreeSet::new();
                        a.options.is_empty()
                            || a.options.len() > 40
                            || a.options.iter().any(|s| !label_ok(s) || !choices.insert(s))
                    } else {
                        !a.options.is_empty()
                    }
                    || a.default.as_ref().is_some_and(|v| !a.accepts(v))
            })
        {
            return Err("Invalid release attribute definitions");
        }
        Ok(())
    }

    pub fn values(&self, mut input: Values) -> Result<Values, &'static str> {
        let mut out = Values::new();
        for a in &self.attributes {
            match input.remove(&a.key).or_else(|| a.default.clone()) {
                Some(value) if a.accepts(&value) => {
                    out.insert(a.key.clone(), value);
                }
                Some(Value::Null) if !a.required => {}
                None if !a.required => {}
                _ => return Err("Invalid or missing release attribute"),
            }
        }
        if !input.is_empty() {
            return Err("Unknown release attribute");
        }
        Ok(out)
    }

}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    /// Git blob IDs, not a mutable checkout path.
    pub script: String,
    pub manifest_blob: Option<String>,
    pub manifest: Manifest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "definition")]
pub enum Configuration {
    Missing,
    Invalid,
    Ready(Definition),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    pub project: ProjectId,
    pub branch: String,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Observation {
    pub checkout: Checkout,
    pub configuration: Configuration,
    #[serde(default)]
    pub checks: crate::project_checks::Observation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AvailableRunner {
    #[serde(default)]
    pub checks: crate::project_checks::Observation,
    pub id: RunnerId,
    pub name: String,
    pub agent_ready: bool,
    pub checkout: Checkout,
    pub configuration: Configuration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub id: RequestId,
    pub project: ProjectId,
    pub runner: RunnerId,
    pub status: Status,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cancel_requested: bool,
    pub started_unix_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_unix_ms: Option<u64>,
    pub script: String,
    pub checkout_commit: Option<String>,
    pub checkout_dirty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    pub attributes: Values,
}

impl Release {
    /// Record the first terminal transition, not later log/result returns.
    pub fn finish(&mut self, status: Status, now_ms: u64) {
        if self.status == Status::Running && status != Status::Running {
            self.status = status;
            self.finished_unix_ms = Some(now_ms.max(self.started_unix_ms));
        }
    }

    pub fn duration_ms(&self) -> Option<u64> {
        if self.status == Status::Running { return None; }
        self.finished_unix_ms?.checked_sub(self.started_unix_ms)
    }

    pub fn duration_text(&self) -> Option<String> {
        let seconds = self.duration_ms()? / 1000;
        Some(if seconds >= 3600 {
            format!("{} h {} min {} s", seconds / 3600, seconds / 60 % 60, seconds % 60)
        } else if seconds >= 60 {
            format!("{} min {} s", seconds / 60, seconds % 60)
        } else {
            format!("{seconds} s")
        })
    }

    pub fn display_tag(&self) -> Option<&str> {
        self.tag.as_deref().or_else(|| {
            ["RESUME_TAG", "RELEASE_TAG", "TAG"].into_iter().find_map(|key| {
                self.attributes.get(key)?.as_str().filter(|tag| !tag.trim().is_empty())
            })
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Detail {
    pub release: Release,
    pub log: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Overview {
    #[serde(default)]
    pub next_before: Option<RequestId>,
    #[serde(default)]
    pub handoffs: Vec<crate::project_checks::Handoff>,
    #[serde(default)]
    pub validations: Vec<crate::project_checks::Run>,
    pub runners: Vec<AvailableRunner>,
    pub history: Vec<Release>,
    pub busy: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FailureNotice {
    pub sequence: u64,
    pub project: ProjectId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub request_id: RequestId,
    pub script: String,
    pub manifest_blob: Option<String>,
    pub runner: Option<RunnerId>,
    pub attributes: Values,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub run: Release,
    pub checkout: Checkout,
    pub definition: Definition,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub script_inputs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Update {
    /// Stable across retries of one report; absent for older runners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_id: Option<RequestId>,
    pub log: String,
    pub checkout: Option<(String, bool)>,
    pub finish: Option<Status>,
    /// Explicit execution classification, never inferred from arbitrary log text.
    /// Older runners have no classification and cannot authorize code repair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureKind>,
}

/// Durable release-result recovery, including executions completed before the
/// Runner/Factory upgrade. The deployment itself must never be executed again.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReturnJob {
    pub release: RequestId,
    pub project: ProjectId,
    pub base: String,
    pub status: Status,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnCommit {
    pub oid: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tags_returned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReturnFailure {
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReturnReceipt {
    pub release: RequestId,
    pub oid: String,
    /// No integration is necessary when the script produced no new commit.
    pub integration: Option<crate::project_sync::Integration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind { Product, Infrastructure }

impl FailureKind {
    pub fn from_receipt(receipt: &str) -> Self {
        if receipt.trim()=="product" {Self::Product} else {Self::Infrastructure}
    }
    pub fn permits_repair(finish: Option<Status>, failure: Option<Self>) -> bool {
        finish==Some(Status::Failed) && failure==Some(Self::Product)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Directive {
    Continue,
    Cancel,
    Stop,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn timed_release() -> Release {
        Release {
            id: RequestId::new(), project: ProjectId::new(), runner: RunnerId::new(),
            status: Status::Running, cancel_requested: false,
            started_unix_ms: 10_000, finished_unix_ms: None,
            script: String::new(), checkout_commit: None, checkout_dirty: None,
            tag: None, attributes: Values::new(),
        }
    }

    #[test]
    fn release_duration_is_fixed_at_the_first_terminal_transition() {
        for status in [Status::Succeeded, Status::Failed, Status::Cancelled] {
            let mut run = timed_release();
            assert_eq!(run.duration_ms(), None);
            run.finish(Status::Running, 11_000);
            assert_eq!(run.finished_unix_ms, None);
            run.finish(status, 3_671_999);
            assert_eq!(run.duration_ms(), Some(3_661_999));
            assert_eq!(run.duration_text().as_deref(), Some("1 h 1 min 1 s"));
            run.finish(Status::Failed, 9_000_000);
            assert_eq!(run.status, status);
            assert_eq!(run.finished_unix_ms, Some(3_671_999));
            let encoded = serde_json::to_value(&run).unwrap();
            let restored: Release = serde_json::from_value(encoded).unwrap();
            assert_eq!(restored.duration_ms(), run.duration_ms());
        }
    }

    #[test]
    fn release_duration_handles_legacy_data_and_clock_boundaries() {
        let mut run = timed_release();
        let legacy = serde_json::to_value(&run).unwrap();
        assert!(legacy.get("finished_unix_ms").is_none());
        let mut restored: Release = serde_json::from_value(legacy).unwrap();
        restored.status = Status::Succeeded;
        assert_eq!(restored.duration_ms(), None);
        run.finish(Status::Succeeded, 9_000);
        assert_eq!(run.duration_text().as_deref(), Some("0 s"));
        run.finished_unix_ms = Some(9_000);
        assert_eq!(run.duration_ms(), None);
        for (elapsed, expected) in [(999, "0 s"), (59_000, "59 s"), (60_000, "1 min 0 s"),
            (3_600_000, "1 h 0 min 0 s"), (90_061_000, "25 h 1 min 1 s")] {
            run.finished_unix_ms = Some(run.started_unix_ms + elapsed);
            assert_eq!(run.duration_text().as_deref(), Some(expected));
        }
    }

    #[test]
    fn release_repair_requires_an_explicit_product_failure_receipt() {
        for finish in [None,Some(Status::Running),Some(Status::Succeeded),Some(Status::Failed),Some(Status::Cancelled)] {
            for failure in [None,Some(FailureKind::Infrastructure),Some(FailureKind::Product)] {
                assert_eq!(FailureKind::permits_repair(finish,failure),
                    finish==Some(Status::Failed) && failure==Some(FailureKind::Product));
            }
        }
        assert_eq!(FailureKind::from_receipt("product\n"),FailureKind::Product);
        for receipt in ["","infrastructure","timeout","401 credentials","product failed","network error"] {
            assert_eq!(FailureKind::from_receipt(receipt),FailureKind::Infrastructure);
        }
        let legacy:Update=serde_json::from_value(json!({"log":"tests failed","finish":"failed","checkout":null})).unwrap();
        assert!(!FailureKind::permits_repair(legacy.finish,legacy.failure));
    }

    #[test]
    fn release_update_receipts_are_optional_for_older_runners() {
        let legacy = json!({"log":"old output","checkout":null,"finish":null});
        let old: Update = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(old.report_id, None);
        assert_eq!(serde_json::to_value(old).unwrap(), legacy);
        let receipt = RequestId::new();
        let update = Update { report_id: Some(receipt), ..Default::default() };
        let restored: Update = serde_json::from_value(serde_json::to_value(update).unwrap()).unwrap();
        assert_eq!(restored.report_id, Some(receipt));
    }

    #[test]
    fn project_release_manifest_remains_readable_by_the_deployed_factory() {
        let raw=include_str!("../../../.factory/release.json");
        let value:Value=serde_json::from_str(raw).unwrap();
        assert!(value.as_object().unwrap().keys().all(|key|
            ["runner_selection","attributes","inputs","github_publish"].contains(&key.as_str())),
            "The upgrade must be launchable by the deployed 0.2.111 Factory and Laptop Runner");
        serde_json::from_str::<Manifest>(raw).unwrap().validate().unwrap();
    }

    #[test]
    fn validates_schema_and_keeps_false_and_zero_as_values() {
        let mut manifest: Manifest = serde_json::from_value(json!({"attributes":[
            {"key":"PUSH","label":"Push","kind":"checkbox","required":true},
            {"key":"COUNT","label":"Count","kind":"number","default":0},
            {"key":"DEST","label":"Destination","kind":"choice","options":["test","prod"]}
        ]}))
        .unwrap();
        assert!(manifest.validate().is_ok());
        assert!(manifest.values(Values::new()).is_err());
        let values = manifest
            .values(Values::from([("PUSH".into(), json!(false))]))
            .unwrap();
        assert_eq!(
            values,
            Values::from([("PUSH".into(), json!(false)), ("COUNT".into(), json!(0))])
        );
        assert!(
            manifest
                .values(Values::from([("PUSH".into(), json!("false"))]))
                .is_err()
        );
        manifest.attributes[2].default = Some(json!("other"));
        assert!(manifest.validate().is_err());
    }

}
