//! Shared, read-only turn reconciliation for Factory and Runner sessions.
//! Native inactivity is never a successful result and never authorizes replay.
use super::*;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractiveTurn {
    Delivering,
    Working,
    NeedsInput,
    Recovering,
    Succeeded,
    Failed,
    Interrupted,
    Stopped,
}

impl InteractiveTurn {
    /// A stopped execution without a native result needs an observation-based
    /// grace fence. A real result receipt does not wait for that fence.
    pub fn terminal(self, idle_grace_elapsed: bool) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Interrupted)
            || self == Self::Stopped && idle_grace_elapsed
    }
}

fn time(value: &Value, field: &str) -> Option<f64> {
    value
        .pointer(field)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
}

/// All timestamps belong to the exact projected prompt. A previous idle marker,
/// result, or assistant response cannot complete a continuation.
pub fn interactive_turn(
    prompt: &Value,
    session: &Value,
    reply: Option<&Value>,
    active: bool,
    inbox: bool,
    questions: bool,
    now: f64,
) -> InteractiveTurn {
    use InteractiveTurn::*;
    if questions {
        return NeedsInput;
    }
    if inbox {
        return Delivering;
    }
    if active {
        return Working;
    }
    let Some(created) = time(prompt, "/time/created") else {
        return Recovering;
    };
    let idle = time(session, "/time/idle");
    let busy = time(session, "/time/busy");
    let ended = idle.is_some_and(|idle| idle >= created && busy.is_none_or(|busy| busy <= idle));
    if ended {
        match session["outcome"].as_str() {
            Some("succeeded") => return Succeeded,
            Some("failed") => return Failed,
            Some("interrupted") => return Interrupted,
            _ => {}
        }
    }
    // The projected assistant is another native result receipt. This repairs a
    // missing session idle projection, not a result inferred from elapsed time.
    if let Some(reply) = reply.filter(|reply| reply["type"] == "assistant") {
        if time(reply, "/time/created").is_some_and(|t| t >= created)
            && time(reply, "/time/completed")
                .is_some_and(|t| t >= created && busy.is_none_or(|busy| busy <= t))
        {
            if reply["finish"] == "stop" {
                return Succeeded;
            }
            if reply.get("error").is_some_and(|v| !v.is_null()) {
                return Failed;
            }
        }
    }
    // /session/active is the execution authority in this server process.
    // After allowing projections to settle, an absent execution with no input
    // or questions is stopped, NOT successful. The caller confirms all reads
    // again before committing this classification.
    let last = reply
        .and_then(|r| time(r, "/time/created"))
        .unwrap_or(created)
        .max(created)
        .max(busy.unwrap_or(created));
    if now >= last && now - last >= 30_000.0 {
        Stopped
    } else {
        Recovering
    }
}

impl OpenCodeClient {
    /// Wake only the oldest eligible user input, with its existing ID. PATCH is
    /// reconciled by identity and can be repeated after a service restart. It neither
    /// interrupts execution nor re-submits a delivered message.
    pub async fn resume_interactive_inbox(
        &self,
        session: &str,
        waiting: usize,
        allowed: impl Fn(&str) -> bool,
    ) -> Result<bool> {
        let inbox = self.session_items(session, "inbox").await?;
        let oldest = inbox
            .as_array()
            .context("Invalid OpenCode inbox")?
            .iter()
            .find(|item| item["type"] == "user" && item["id"].as_str().is_some_and(&allowed));
        let Some(item) = oldest else { return Ok(false) };
        let id = item["id"]
            .as_str()
            .context("Missing inbox message identity")?;
        if waiting == 0 && !self.active(session).await? {
            // Questions may have appeared since the scheduler's first read.
            for kind in ["form", "permission"] {
                if !self
                    .session_items(session, kind)
                    .await?
                    .as_array()
                    .context("Invalid OpenCode questions")?
                    .is_empty()
                {
                    return Ok(true);
                }
            }
            if !self.active(session).await? && !self.steer_inbox_prompt(session, id).await? {
                ensure!(
                    self.message(session, id)
                        .await?
                        .is_some_and(|m| m["type"] == "user"),
                    "Queued OpenCode prompt disappeared before automatic continuation"
                );
            }
        }
        Ok(true)
    }

    /// Read projections for one immutable prompt identity. Errors propagate to
    /// the executor's retry loop; a failed GET is never treated as absence.
    pub async fn observe_interactive_turn(
        &self,
        session: &str,
        message: &str,
    ) -> Result<InteractiveTurn> {
        let first = self.observe_interactive_turn_once(session, message).await?;
        if matches!(
            first,
            InteractiveTurn::Succeeded
                | InteractiveTurn::Failed
                | InteractiveTurn::Interrupted
                | InteractiveTurn::Stopped
        ) {
            // Exclude inbox delivery / answer / execution races before the
            // caller publishes a terminal receipt for this command.
            let second = self.observe_interactive_turn_once(session, message).await?;
            if first != second {
                return Ok(InteractiveTurn::Recovering);
            }
        }
        Ok(first)
    }

    async fn observe_interactive_turn_once(
        &self,
        session: &str,
        message: &str,
    ) -> Result<InteractiveTurn> {
        let inbox = self.session_items(session, "inbox").await?;
        let pending = inbox
            .as_array()
            .context("Invalid OpenCode inbox")?
            .iter()
            .any(|item| item["type"] == "user" && item["id"] == message);
        let prompt = self.message(session, message).await?;
        let mut questions = false;
        for kind in ["form", "permission"] {
            questions |= !self
                .session_items(session, kind)
                .await?
                .as_array()
                .context("Invalid OpenCode questions")?
                .is_empty();
        }
        let replies = self
            .session_items(session, "message?type=assistant&order=desc&limit=1")
            .await?;
        let reply = replies
            .as_array()
            .context("Invalid OpenCode messages")?
            .first();
        let native = self
            .session(session)
            .await?
            .context("OpenCode session missing during reconciliation")?;
        ensure!(native["id"] == session, "OpenCode session identity differs");
        let active = self.active(session).await?;
        let Some(prompt) = prompt else {
            return Ok(if questions {
                InteractiveTurn::NeedsInput
            } else if pending {
                InteractiveTurn::Delivering
            } else if active {
                InteractiveTurn::Working
            } else {
                InteractiveTurn::Recovering
            });
        };
        ensure!(
            prompt["id"] == message && prompt["type"] == "user",
            "OpenCode prompt identity differs"
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as f64;
        Ok(interactive_turn(
            &prompt, &native, reply, active, pending, questions, now,
        ))
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/interactive/support/interactive_roles_share_receipt_recovery_without_replay_or_old_turn_completion.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/interactive/support/interactive_reconciliation_retries_reads_and_wakes_only_the_oldest_input.rs"));
