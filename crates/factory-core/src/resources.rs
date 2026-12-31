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
        self.workspace_error
            .as_ref()
            .is_none_or(|message| !message.is_empty() && message.len() <= 2048)
            && self
                .host_cpu_percent
                .is_none_or(|v| v.is_finite() && (0.0..=100.0).contains(&v))
            && self
                .process_cpu_percent
                .is_none_or(|v| v.is_finite() && v >= 0.0)
            && self
                .own_process_memory_bytes
                .is_none_or(|bytes| bytes <= self.process_memory_bytes)
            && self.host_memory_used_bytes <= self.host_memory_total_bytes
            && self.logical_cpus.is_none_or(|v| v > 0)
    }
}

#[cfg(test)]
#[path = "../tests/unit/resources/tests.rs"]
mod tests;
