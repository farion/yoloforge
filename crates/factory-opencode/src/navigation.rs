//! Native inventory: never infer a process exit from an assistant's outcome.
use super::*;
use factory_core::ExternalQuestion;
use factory_protocol::subagents::{NativeShell, Subagent};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub struct NativeNavigation {
    pub sessions: Vec<Subagent>,
    pub native: BTreeMap<String, Value>,
    pub shells: Vec<NativeShell>,
    pub questions: Vec<ExternalQuestion>,
}

pub(crate) fn session_state(
    info: &Value,
    active: bool,
    questions: bool,
) -> (String, Option<u64>, Option<u64>) {
    let start = info["time"]["created"].as_u64();
    let busy = info["time"]["busy"].as_u64();
    let idle = info["time"]["idle"].as_u64();
    if questions {
        return ("needs_input".into(), start, None);
    }
    if active || busy.is_some_and(|busy| idle.is_none_or(|idle| busy > idle)) {
        return ("working".into(), start, None);
    }
    let outcome = info["outcome"]
        .as_str()
        .filter(|s| matches!(*s, "succeeded" | "failed" | "interrupted"));
    (outcome.unwrap_or("idle").into(), start, outcome.and(idle))
}

impl OpenCodeClient {
    pub async fn navigation(&self, root: &str, known: &[NativeShell]) -> Result<NativeNavigation> {
        let Some(info) = self.session(root).await? else {
            // Native deletion is not completion. Preserve archived sessions;
            // only the native shell inventory can settle remaining processes.
            return self
                .navigation_shells(root, BTreeMap::new(), Vec::new(), Vec::new(), known)
                .await;
        };
        let active = self
            .request(Method::GET, "/api/session/active", None)
            .await?
            .context("Active sessions unavailable")?;
        let active = active["data"]
            .as_object()
            .context("Invalid active sessions")?;
        let mut result = Vec::new();
        let mut native = BTreeMap::new();
        let mut questions = Vec::new();
        let mut queue = std::collections::VecDeque::from([info]);
        let mut seen = BTreeSet::new();
        while let Some(info) = queue.pop_front() {
            let id = info["id"]
                .as_str()
                .context("Native session ID missing")?
                .to_owned();
            ensure!(seen.insert(id.clone()), "Repeated native child session");
            let before = questions.len();
            for (resource, kind) in [
                ("form", QuestionKind::Form),
                ("permission", QuestionKind::Permission),
            ] {
                for payload in self
                    .session_items(&id, resource)
                    .await?
                    .as_array()
                    .context("Invalid native questions")?
                {
                    questions.push(ExternalQuestion {
                        kind,
                        external_id: payload["id"]
                            .as_str()
                            .context("Native question ID missing")?
                            .into(),
                        payload: payload.clone(),
                    });
                }
            }
            if id != root {
                let (status, started_unix_ms, ended_unix_ms) =
                    session_state(&info, active.contains_key(&id), questions.len() > before);
                result.push(Subagent {
                    session_id: id.clone(),
                    parent_session_id: info["parentID"]
                        .as_str()
                        .context("Native parent missing")?
                        .into(),
                    title: info["title"]
                        .as_str()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("Subagent")
                        .chars()
                        .take(400)
                        .collect(),
                    complete: false,
                    status: Some(status),
                    started_unix_ms,
                    ended_unix_ms,
                });
            }
            let mut cursor = None;
            loop {
                let (children, next) = self.session_children(&id, cursor.as_deref()).await?;
                queue.extend(children);
                if next.is_none() {
                    break;
                }
                cursor = next;
            }
            native.insert(id, info);
        }
        self.navigation_shells(root, native, result, questions, known)
            .await
    }

    async fn navigation_shells(
        &self,
        root: &str,
        native: BTreeMap<String, Value>,
        sessions: Vec<Subagent>,
        questions: Vec<ExternalQuestion>,
        known: &[NativeShell],
    ) -> Result<NativeNavigation> {
        let mut directories = native
            .values()
            .filter_map(|s| s["location"]["directory"].as_str().map(str::to_owned))
            .collect::<BTreeSet<_>>();
        directories.extend(
            known
                .iter()
                .filter(|s| s.status == "running" || s.output_cursor < s.output_size)
                .map(|s| s.directory.clone()),
        );
        let mut inventory = BTreeMap::new();
        for directory in directories {
            let list = self.location_get("/api/shell", &directory).await?;
            for info in list.as_array().context("Invalid native shell list")? {
                let sid = info["metadata"]["sessionID"].as_str().unwrap_or_default();
                if sid == root
                    || native.contains_key(sid)
                    || known.iter().any(|s| s.session_id == sid)
                {
                    inventory.insert(
                        info["id"]
                            .as_str()
                            .context("Native shell ID missing")?
                            .to_owned(),
                        (directory.clone(), info.clone()),
                    );
                }
            }
        }
        let absent = known
            .iter()
            .filter(|s| {
                (s.status == "running" || s.output_cursor < s.output_size)
                    && !inventory.contains_key(&s.id)
            })
            .collect::<Vec<_>>();
        for old in absent {
            let info = self
                .shell_get(&format!("/api/shell/{}", old.id), &old.directory)
                .await?;
            inventory.insert(old.id.clone(),(old.directory.clone(),info.unwrap_or_else(||serde_json::json!({
                "id":old.id,"command":old.command,"status":"removed","metadata":{"sessionID":old.session_id},
                "time":{"started":old.started_unix_ms}
            }))));
        }
        let mut shells = Vec::new();
        let by_id = known.iter().map(|s| (&s.id, s)).collect::<BTreeMap<_, _>>();
        for (id, (directory, info)) in inventory {
            let previous = by_id
                .get(&id)
                .copied()
                .filter(|s| Some(s.started_unix_ms) == info["time"]["started"].as_u64());
            let mut shell = NativeShell {
                id: id.clone(),
                directory: directory.clone(),
                session_id: info["metadata"]["sessionID"]
                    .as_str()
                    .context("Native shell owner missing")?
                    .into(),
                command: info["command"]
                    .as_str()
                    .context("Native command missing")?
                    .into(),
                status: info["status"]
                    .as_str()
                    .context("Native shell status missing")?
                    .into(),
                started_unix_ms: info["time"]["started"]
                    .as_u64()
                    .context("Native shell start missing")?,
                ended_unix_ms: info["time"]["completed"].as_u64(),
                output: String::new(),
                output_cursor: previous.map_or(0, |s| s.output_cursor),
                output_start: previous.map_or(0, |s| s.output_cursor),
                output_size: previous.map_or(0, |s| s.output_cursor),
                observed_unix_ms: 0,
                revision: 0,
            };
            let complete = previous.is_some_and(|s| {
                s.status == shell.status
                    && s.ended_unix_ms == shell.ended_unix_ms
                    && matches!(s.status.as_str(), "exited" | "timeout" | "killed")
                    && s.output_cursor == s.output_size
            });
            if shell.status != "removed" && !complete {
                let path = format!(
                    "/api/shell/{id}/output?cursor={}&limit=65536",
                    shell.output_cursor
                );
                if let Some(page) = self.shell_get(&path, &directory).await? {
                    let cursor = page["cursor"]
                        .as_u64()
                        .context("Native output cursor missing")?;
                    let size = page["size"]
                        .as_u64()
                        .context("Native output size missing")?;
                    ensure!(
                        cursor >= shell.output_cursor,
                        "Native shell output cursor regressed"
                    );
                    shell.output.push_str(
                        page["output"]
                            .as_str()
                            .context("Native shell output missing")?,
                    );
                    shell.output_cursor = cursor;
                    shell.output_size = size;
                }
            }
            shells.push(shell);
        }
        Ok(NativeNavigation {
            sessions,
            native,
            shells,
            questions,
        })
    }

    async fn shell_get(&self, path: &str, directory: &str) -> Result<Option<Value>> {
        let mut url = Url::parse(&format!(
            "{}{}",
            self.endpoint().trim_end_matches('/'),
            path
        ))?;
        url.query_pairs_mut()
            .append_pair("location[directory]", directory);
        let response = self
            .client
            .get(url)
            .basic_auth("opencode", Some(&self.registration.password))
            .send()
            .await?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let response = response.error_for_status()?.json::<Value>().await?;
        ensure!(
            response["location"]["directory"] == directory,
            "Native shell response belongs to another location"
        );
        Ok(Some(response["data"].clone()))
    }
}

#[cfg(test)]
#[path = "../tests/unit/navigation.rs"]
mod tests;
