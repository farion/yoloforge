use super::*;
use std::borrow::Cow;

pub(super) struct Rework<'a> {
    pub followup: &'a str,
    context: &'a str,
}

impl<'a> Rework<'a> {
    pub(super) fn parse(text: &'a str, spec: &AgentSpec) -> Option<Self> {
        let (context, followup) = Self::envelope(text, spec)?;
        let handoff = factory_core::prompts::implementer_handoff(false);
        let followup = followup.trim_end();
        let followup = followup
            .strip_suffix(handoff.trim_end())
            .unwrap_or(followup);
        // The configured Factory prompt can wrap the follow-up before Runner
        // handoff. Checkpoint instructions can follow the known wrapper.
        let end = [
            embedded_prompt!("implementer/worktree-tag-policy.md"),
            embedded_prompt!("implementer/target-git-handoff.md"),
        ]
        .iter()
        .filter_map(|git| {
            let wrapper = factory_core::prompts::implementer_prompt("", &spec.profile, git);
            followup.rfind(wrapper.trim_end())
        })
        .max()
        .unwrap_or(followup.len());
        Some(Self {
            followup: followup[..end].trim_end(),
            context,
        })
    }

    pub(super) fn envelope(text: &'a str, spec: &AgentSpec) -> Option<(&'a str, &'a str)> {
        if !matches!(spec.role.as_str(), "" | "implementer")
            || spec.manual_turn
            || spec.user_prompt.as_deref() != Some("")
        {
            return None;
        }
        let goal =
            embedded_prompt!("implementer/rework-current-goal.md").strip_suffix("{context}")?;
        let tail = text.strip_prefix(goal)?;
        let template = embedded_prompt!("implementer/review-rework.md");
        let (boundary, _) = template.strip_prefix("{goal}")?.split_once("{followup}")?;
        tail.split_once(boundary)
    }

    pub(super) fn show_context(&self, ui: &mut egui::Ui) {
        let parsed = serde_json::from_str::<Value>(self.context);
        if parsed
            .as_ref()
            .is_ok_and(|v| v.as_array().is_some_and(Vec::is_empty))
        {
            return;
        }
        ui.label(
            RichText::new(crate::tr!("Übernommene Nutzervorgaben"))
                .monospace()
                .strong(),
        );
        match parsed {
            Ok(Value::Array(entries)) => {
                for (index, entry) in entries.iter().enumerate() {
                    if index != 0 {
                        ui.add_space(line_height(ui));
                    }
                    ui.push_id(index, |ui| context_value(ui, entry));
                }
            }
            _ => read_text(ui, self.context, true),
        }
    }
}

fn context_value(ui: &mut egui::Ui, value: &Value) {
    match value {
        Value::Object(object) if !object.is_empty() => {
            // Present the original request, then its continuations and answers.
            const ORDER: &[&str] = &[
                "user",
                "followup_prompts",
                "answered_questions",
                "question",
                "answer",
            ];
            let ordered = ORDER.iter().filter_map(|&key| object.get_key_value(key));
            let other = object
                .iter()
                .filter(|(key, _)| !ORDER.contains(&key.as_str()));
            for (key, value) in ordered.chain(other) {
                let heading = match key.as_str() {
                    "user" if value.is_null() => continue,
                    "user" => crate::tr!("Nutzervorgabe"),
                    "followup_prompts" | "answered_questions"
                        if value.as_array().is_some_and(Vec::is_empty) =>
                    {
                        continue
                    }
                    "followup_prompts" => crate::tr!("Weitere Nutzervorgaben"),
                    "answered_questions" => crate::tr!("Beantwortete Rückfragen"),
                    "intent_requirements" => crate::tr!("Intent-Anforderungen"),
                    "question" | "questions" => crate::tr!("Frage"),
                    "answer" => crate::tr!("Antwort"),
                    "accepted_unix_ms" => crate::tr!("Erfasst (Unix-ms)"),
                    _ => key,
                };
                ui.label(RichText::new(heading).monospace().color(MUTED));
                ui.indent(heading, |ui| context_value(ui, value));
            }
        }
        Value::Array(values) if !values.is_empty() => {
            for (index, value) in values.iter().enumerate() {
                ui.push_id(index, |ui| context_value(ui, value));
            }
        }
        _ => {
            let text = value
                .as_str()
                .map_or_else(|| Cow::Owned(value.to_string()), Cow::Borrowed);
            read_text(ui, &text, true);
        }
    }
}

/// Describe the archived request, never infer execution progress from it.
pub(super) fn purpose<'a>(role: &str, text: &'a str) -> &'a str {
    match role {
        "merger"
            if text.contains("Resolve the Git conflict ")
                || text.contains("Resolve the integration conflict only.")
                || text.contains("Resolve the reviewed change against the target pin") =>
        {
            crate::tr!("Merge-Konflikte beheben und Ergebnis prüfen")
        }
        "merger" if text.contains("This is automatic maintenance, not a\nuser conversation.") => {
            crate::tr!("Fehlgeschlagene Projektprüfung reparieren")
        }
        "merger" => crate::tr!("Änderungen integrieren und prüfen"),
        "reviewer" => crate::tr!("Umsetzung prüfen und Review erstellen"),
        "supervisor" => crate::tr!("Session auswerten und nächsten Schritt bestimmen"),
        "memorizer" | "orchestrator-memory" => crate::tr!("Projektwissen aus der Session sichern"),
        "orchestrator-question" => crate::tr!("Rückfrage zum Intent vorbereiten"),
        "orchestrator" => crate::tr!("Intent einordnen und nächste Schritte planen"),
        _ => text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or(text),
    }
}
