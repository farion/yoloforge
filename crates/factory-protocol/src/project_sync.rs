use factory_core::{ProjectId, RegistrationId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Checkout confirmation against the current shared Git bases, not commit or intent counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerStatus {
    pub projects: usize,
    pub behind: usize,
    pub blocked: usize,
    pub syncing: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Activity {
    pub attempt: factory_core::RequestId,
    pub oid: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct State {
    pub head: Option<String>,
    pub conflict: Vec<String>,
    pub revision: u64,
    pub bootstrap_ms: u64,
    pub observed: BTreeMap<String, String>,
    pub replace: BTreeMap<String, String>,
    /// Runner checkout failures, retained until that runner verifies recovery.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocked: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub branch: String,
    pub local: Vec<String>,
    pub legacy: Option<String>,
    pub external: Option<String>,
    pub initialize: bool,
    pub state: State,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    pub registration: RegistrationId,
    pub source: String,
    pub oid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Download {
    pub oid: String,
    pub from: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Resolve {
    pub revision: u64,
    /// None requests a merge. A commit must be one of the conflicting tips.
    pub commit: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_sync_payloads_remain_readable_without_error_fields() {
        let state: State = serde_json::from_value(serde_json::json!({
            "head": null, "conflict": [], "revision": 0, "bootstrap_ms": 0,
            "observed": {}, "replace": {},
        })).unwrap();
        assert!(state.blocked.is_empty());
        let input: Input = serde_json::from_value(serde_json::json!({
            "registration": RegistrationId::new(), "source": "cache", "oid": "a".repeat(40),
        })).unwrap();
        assert!(input.error.is_none());
        assert!(serde_json::to_value(state).unwrap().get("blocked").is_none());
        assert!(serde_json::to_value(input).unwrap().get("error").is_none());
    }

    #[test]
    fn checkout_blockers_round_trip_with_the_project_revision() {
        let state = State {
            head: Some("a".repeat(40)), revision: 12,
            blocked: [("runner".into(), "Commit local changes; retry is automatic".into())].into(),
            ..Default::default()
        };
        assert_eq!(serde_json::from_value::<State>(serde_json::to_value(&state).unwrap()).unwrap(), state);
    }
}
