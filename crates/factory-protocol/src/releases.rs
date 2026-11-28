use factory_core::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const CAPABILITY: &str = "project-releases-v1";
pub const AGENT_ROLE: &str = "release-agent";
pub const AGENT_WORKSPACE: &str = "factory:release-agent";
pub const AGENT_SESSION_MISSING: &str = "Release Agent session no longer exists; reopening it.";
pub const SCRIPT: &str = ".factory/release.sh";
pub const MANIFEST: &str = ".factory/release.json";
pub const LOG_LIMIT: usize = 1024 * 1024;
pub const AGENT_INSTRUCTIONS: &str = "You are the project Release Agent, working directly in the existing target-branch checkout. You may modify any project file. Create or update .factory/release.sh (Bash) and optionally .factory/release.json, and commit the changes on the target branch without a separate review. Preserve unrelated user changes. Do not run the release script or perform release actions (tagging, pushing, uploading, deploying); those are reserved for an explicitly started Release. Use syntax checks or inert fixtures only. The JSON manifest has optional runner_selection (boolean) and attributes (array). Each attribute has key (A-Z, digits, underscore; start with A-Z), label, kind (checkbox, text, number, choice), optional required (boolean) and default (typed JSON), and options (string array for choice only). The script receives FACTORY_RELEASE_<key> variables, FACTORY_RELEASE_ID and FACTORY_RELEASE_RUNNER_ID, and runs with the checkout as its current directory. A missing optional value is unset; checkboxes may be true or false. The script decides how to handle dirty files and exits nonzero on failure.";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub runner_selection: bool,
    #[serde(default)]
    pub attributes: Vec<Attribute>,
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
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AvailableRunner {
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
    pub started_unix_ms: u64,
    pub script: String,
    pub checkout_commit: Option<String>,
    pub checkout_dirty: Option<bool>,
    pub attributes: Values,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Detail {
    pub release: Release,
    pub log: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Overview {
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub run: Release,
    pub checkout: Checkout,
    pub definition: Definition,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Update {
    pub log: String,
    pub checkout: Option<(String, bool)>,
    pub finish: Option<Status>,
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
