//! Small, durable facts extracted from the native session log. No transcript
//! text, tool output, filesystem access or database is needed by this reducer.
use crate::statistics::{ActivityCursor, FileObservation, Interval, Observation};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeStatisticFile {
    pub path: String,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
    #[serde(default)]
    pub states: Option<(
        crate::statistics_measurements::FileState,
        crate::statistics_measurements::FileState,
    )>,
    #[serde(default = "present")]
    pub before_exists: bool,
    #[serde(default = "present")]
    pub after_exists: bool,
    #[serde(default = "present")]
    pub complete: bool,
}
fn present() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeStatisticEvent {
    pub sequence: u64,
    pub at_ms: u64,
    pub kind: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub tool_id: Option<String>,
    #[serde(default)]
    pub wait_id: Option<String>,
    #[serde(default)]
    pub file_order: u64,
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub files: Vec<NativeStatisticFile>,
    #[serde(default)]
    pub missing_files: bool,
}

impl NativeStatisticEvent {
    pub fn from_log(value: &Value) -> Option<Self> {
        let sequence = value.pointer("/durable/seq")?.as_u64()?;
        let at = value["created"].as_f64()?;
        if !at.is_finite() || at < 0.0 || at > i64::MAX as f64 {
            return None;
        }
        let kind = value["type"].as_str()?;
        let capture = &value["metadata"]["factory_statistics"];
        let lifecycle = matches!(
            kind,
            "session.execution.started"
                | "session.execution.succeeded"
                | "session.execution.failed"
                | "session.execution.interrupted"
        );
        if !lifecycle && capture.is_null() {
            return None;
        }
        let mut files = Vec::new();
        let mut missing_files = capture["missing"].as_bool().unwrap_or(false);
        if let Some(entries) = capture["files"].as_array() {
            for entry in entries {
                let file = (|| {
                    let states = if entry["states"].is_null() {
                        None
                    } else {
                        Some(serde_json::from_value(entry["states"].clone()).ok()?)
                    };
                    let (before, after) = if states.is_some() {
                        (vec![], vec![])
                    } else {
                        (
                            decode_hex(entry["before"].as_str()?)?,
                            decode_hex(entry["after"].as_str()?)?,
                        )
                    };
                    Some(NativeStatisticFile {
                        path: entry["path"].as_str()?.to_owned(),
                        before,
                        after,
                        states,
                        before_exists: entry["before_exists"].as_bool().unwrap_or(true),
                        after_exists: entry["after_exists"].as_bool().unwrap_or(true),
                        complete: entry["complete"].as_bool().unwrap_or(true),
                    })
                })();
                if let Some(file) = file {
                    files.push(file);
                } else {
                    missing_files = true;
                }
            }
        }
        Some(Self {
            sequence,
            at_ms: at as u64,
            kind: kind.into(),
            origin: String::new(),
            tool_id: (kind.starts_with("session.tool.") || kind == "session.file.boundary")
                .then(|| value["data"]["id"].as_str().map(str::to_owned))
                .flatten(),
            wait_id: kind
                .starts_with("session.wait.")
                .then(|| value["data"]["id"].as_str().map(str::to_owned))
                .flatten(),
            file_order: capture["order"].as_u64().unwrap_or(0),
            message_id: capture["message_id"]
                .as_str()
                .or_else(|| value["data"]["assistantMessageID"].as_str())
                .map(str::to_owned),
            files,
            missing_files,
        })
    }

    pub fn observations(&self) -> Vec<FileObservation> {
        self.files
            .iter()
            .enumerate()
            .map(|(position, file)| FileObservation {
                measurement: file.states.as_ref().map(|(before, after)| {
                    let (added, removed) = if file.complete {
                        before.delta(after)
                    } else {
                        (0, 0)
                    };
                    crate::statistics_measurements::FileMeasurement {
                        path: file.path.clone(),
                        before_hash: before.identity(file.before_exists),
                        after_hash: after.identity(file.after_exists),
                        before_exists: file.before_exists,
                        after_exists: file.after_exists,
                        complete: file.complete,
                        binary: before.binary || after.binary,
                        added,
                        removed,
                    }
                }),
                source_position: position,
                tool_id: format!("native/{}", self.sequence),
                path: file.path.clone(),
                before: file.before.clone(),
                after: file.after.clone(),
                at_ms: self.at_ms,
                before_exists: file.before_exists,
                after_exists: file.after_exists,
                complete: file.complete,
                reported_delta: None,
                reported_binary: false,
            })
            .collect()
    }

    /// Only actual execution and wait transitions delimit activity. A child's
    /// creation-to-deletion lifetime is never substituted for active time.
    pub fn observe(&self, state: &mut NativeActivity) -> Observation {
        if self.sequence <= state.cursor.sequence {
            return Observation::default();
        }
        let unfinished = self.kind == "session.execution.started" && state.executing;
        let closed_tail = unfinished
            .then(|| {
                state.cursor.kind.as_ref().map(|kind| Interval {
                    kind: kind.clone(),
                    start: state.cursor.since,
                    end: state
                        .observed_through
                        .min(self.at_ms)
                        .max(state.cursor.since),
                })
            })
            .flatten()
            .filter(|interval| interval.end > interval.start);
        if unfinished {
            // A new execution is not evidence that the old one ran throughout
            // a crash/outage. Its unclosed tail stays missing, not elapsed time.
            state.cursor.kind = None;
            state.cursor.since = self.at_ms.max(state.cursor.since);
        }
        match self.kind.as_str() {
            "session.execution.started" => state.executing = true,
            "session.execution.succeeded"
            | "session.execution.failed"
            | "session.execution.interrupted" => state.executing = false,
            "session.wait.started" => {
                if let Some(id) = &self.wait_id {
                    state.waits.insert(id.clone());
                }
            }
            "session.wait.ended" => {
                if let Some(id) = &self.wait_id {
                    state.waits.remove(id);
                }
            }
            _ => {}
        }
        let next = if !state.waits.is_empty() {
            Some("user_wait")
        } else if state.executing {
            Some("active")
        } else {
            None
        };
        let mut out = Observation::default();
        if unfinished {
            out.count("coverage", "activity_missing_terminal", "", 1);
        }
        if let Some(interval) = closed_tail {
            out.intervals.push(interval);
        }
        if let Some(interval) = state.cursor.advance(self.sequence, self.at_ms, next) {
            out.intervals.push(interval);
        }
        if state.cursor.kind.is_some() {
            state.observed_through = state.observed_through.max(self.at_ms);
        }
        if self.missing_files {
            out.count("coverage", "tools_without_file_measurements", "", 1);
        }
        out
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NativeActivity {
    pub cursor: ActivityCursor,
    pub executing: bool,
    pub waits: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub observed_through: u64,
}

pub fn observed_open_interval(
    kind: Option<&str>,
    since: u64,
    known: u64,
    observed: u64,
    running: u64,
) -> Option<Interval> {
    let kind = kind?;
    let through = match kind {
        "active" => running,
        "user_wait" => observed,
        _ => return None,
    };
    Some(Interval {
        kind: kind.into(),
        start: since,
        end: known.max(through).max(since),
    })
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    text.as_bytes()
        .chunks_exact(2)
        .map(|p| {
            let a = (p[0] as char).to_digit(16)?;
            let b = (p[1] as char).to_digit(16)?;
            Some((a * 16 + b) as u8)
        })
        .collect()
}

/// One operation source replaces (rather than adds to) its legacy tool delta.
/// Historical tools with no capture keep their original reported coverage.
pub fn captured_file_coverage(
    message: &Value,
    captured: &std::collections::BTreeSet<String>,
    out: &mut Observation,
) {
    let mut seen = std::collections::BTreeSet::new();
    let mut measured = 0;
    for part in ["content", "parts"]
        .iter()
        .flat_map(|key| message[*key].as_array().into_iter().flatten())
    {
        let Some(id) = part["id"].as_str() else {
            continue;
        };
        if part["type"] != "tool" || !captured.contains(id) || !seen.insert(id) {
            continue;
        }
        if !matches!(
            part["state"]["status"].as_str(),
            Some(
                "completed"
                    | "succeeded"
                    | "error"
                    | "failed"
                    | "cancelled"
                    | "canceled"
                    | "aborted"
                    | "interrupted"
            )
        ) {
            continue;
        }
        let name = part["name"]
            .as_str()
            .or_else(|| part["tool"].as_str())
            .unwrap_or("");
        if matches!(
            crate::statistics::tool_category(name),
            "write_edit" | "shell"
        ) && !crate::statistics::file_observations(&serde_json::json!({"content":[part]}), None)
            .iter()
            .any(|f| f.complete)
        {
            measured += 1;
        }
    }
    if let Some(value) = out.counts.get_mut(&(
        "coverage".into(),
        "tools_without_file_measurements".into(),
        "".into(),
    )) {
        *value = value.saturating_sub(measured);
    }
}

#[derive(Clone, Debug)]
pub struct FileChainLink {
    pub before: Option<String>,
    pub after: Option<String>,
    pub final_boundary: bool,
}
pub fn file_chain_complete(files: &[FileChainLink]) -> bool {
    !files.is_empty()
        && !files[0].final_boundary
        && files
            .iter()
            .all(|f| f.before.is_some() && f.after.is_some())
        && files
            .windows(2)
            .all(|p| p[1].final_boundary || p[0].after == p[1].before)
}

/// A runner summary measured the exact initial/final content identities.
/// Missing intermediate tool captures affect editing volume, not that net diff.
pub fn file_net_complete(files: &[FileChainLink], measured_endpoints: bool) -> bool {
    if measured_endpoints {
        return files.first().is_some_and(|file| {
            !file.final_boundary
                && file.before.is_some()
                && files.last().is_some_and(|file| file.after.is_some())
        });
    }
    file_chain_complete(files)
}

#[cfg(test)]
#[path = "../tests/unit/statistics_native/tests.rs"]
mod tests;
