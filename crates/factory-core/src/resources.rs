//! Lightweight, transient resource telemetry. Never part of durable task state.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResourceUsage {
    /// Runner workspace filesystem probe; absent on non-runner processes and older peers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_error: Option<String>,
    pub captured_unix_ms: u64,
    /// Host-wide usage, normalized across all logical CPUs (0..100).
    pub host_cpu_percent: Option<f32>,
    pub host_memory_used_bytes: u64,
    pub host_memory_total_bytes: u64,
    /// Logical CPUs available to the runner process (including affinity limits).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_cpus: Option<u32>,
    /// This process and its descendants; 100% corresponds to one logical CPU.
    pub process_cpu_percent: Option<f32>,
    /// RSS of this process alone, from the same observation as the tree total.
    /// Older peers only report the process-tree total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_process_memory_bytes: Option<u64>,
    /// Sum of RSS for this process and its descendants.
    pub process_memory_bytes: u64,
}

impl ResourceUsage {
    pub fn valid(&self) -> bool {
        self.workspace_error.as_ref().is_none_or(|message| !message.is_empty() && message.len() <= 2048)
            && self.host_cpu_percent.is_none_or(|v| v.is_finite() && (0.0..=100.0).contains(&v))
            && self.process_cpu_percent.is_none_or(|v| v.is_finite() && v >= 0.0)
            && self.own_process_memory_bytes.is_none_or(|bytes| bytes <= self.process_memory_bytes)
            && self.host_memory_used_bytes <= self.host_memory_total_bytes
            && self.logical_cpus.is_none_or(|v| v > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_samples_reject_invalid_numbers_but_allow_multiple_busy_cores() {
        let mut usage = ResourceUsage {
            workspace_error: None,
            captured_unix_ms: 1, host_cpu_percent: Some(50.0),
            host_memory_used_bytes: 10, host_memory_total_bytes: 20,
            logical_cpus: None,
            process_cpu_percent: Some(250.0), process_memory_bytes: 5,
            own_process_memory_bytes: Some(2),
        };
        assert!(usage.valid());
        usage.host_cpu_percent = Some(f32::NAN);
        assert!(!usage.valid());
        usage.host_cpu_percent = Some(101.0);
        assert!(!usage.valid());
        usage.host_cpu_percent = None;
        usage.process_cpu_percent = Some(-1.0);
        assert!(!usage.valid());
        usage.process_cpu_percent = None;
        assert!(usage.valid(), "The first sample has no CPU delta yet");
        usage.host_memory_used_bytes = 21;
        assert!(!usage.valid());
    }

    #[test]
    fn own_memory_is_optional_for_old_peers_and_cannot_exceed_tree_memory() {
        let legacy=serde_json::json!({"captured_unix_ms":1,"host_cpu_percent":null,
            "host_memory_used_bytes":10,"host_memory_total_bytes":20,
            "process_cpu_percent":null,"process_memory_bytes":5});
        let mut usage:ResourceUsage=serde_json::from_value(legacy.clone()).unwrap();
        assert!(usage.own_process_memory_bytes.is_none());
        assert_eq!(serde_json::to_value(&usage).unwrap(),legacy);
        usage.own_process_memory_bytes=Some(6);
        assert!(!usage.valid());
        usage.own_process_memory_bytes=Some(5);
        assert!(usage.valid());
    }
}
