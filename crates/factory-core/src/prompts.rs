//! Build-time inclusion of the workspace's Markdown prompt sources.

pub const FACTORY_CONTEXT_SYSTEM: &str = crate::embedded_prompt!("shared/factory-context.md");

/// Remove the Markdown file's final line ending, not any prompt whitespace.
#[doc(hidden)]
pub const fn without_file_newline(text: &str) -> &str {
    if matches!(text.as_bytes().last(), Some(b'\n')) {
        let end = if text.len() >= 2 && text.as_bytes()[text.len() - 2] == b'\r' {
            text.len() - 2
        } else {
            text.len() - 1
        };
        text.split_at(end).0
    } else {
        text
    }
}

/// Embed a plain prompt or format a Markdown template with named Rust arguments.
#[macro_export]
macro_rules! embedded_prompt {
    ($path:literal) => {
        $crate::prompts::without_file_newline(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"), "/../../prompts/", $path
        )))
    };
    ($path:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut text = format!(
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../prompts/", $path)),
            $($name = $value),+
        );
        // Strip only the template's final line ending, not one supplied by an argument.
        const TEMPLATE: &str =
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../prompts/", $path));
        const ENDING_LEN: usize =
            TEMPLATE.len() - $crate::prompts::without_file_newline(TEMPLATE).len();
        text.truncate(text.len() - ENDING_LEN);
        text
    }};
}

/// Include only configured execution details; an empty profile adds no heading.
pub fn implementer_prompt(prompt: &str, profile: &crate::ExecutionProfile, git: &str) -> String {
    let mut details = String::new();
    for (label, value) in [
        ("Toolchain", &profile.toolchain),
        ("Start command", &profile.start_command),
        ("Test command", &profile.test_command),
    ] {
        if !value.trim().is_empty() {
            if details.is_empty() {
                details.push_str("\n\nProject execution profile:");
            }
            details.push_str(&format!("\n{label}: {value}"));
        }
    }
    embedded_prompt!(
        "implementer/worktree.md",
        prompt = prompt,
        profile = details,
        git = git
    )
}

/// Select the handoff policy before submission, rather than asking the agent
/// to infer the session's operating mode from contradictory instructions.
pub fn implementer_handoff(manual_turn: bool) -> String {
    let policy = if manual_turn {
        embedded_prompt!("implementer/manual-handoff.md")
    } else {
        embedded_prompt!("implementer/factory-handoff.md")
    };
    format!(
        "{policy}\n{}",
        embedded_prompt!("implementer/handoff-result.md")
    )
}

#[cfg(test)]
#[path = "../tests/unit/prompts/tests.rs"]
mod tests;
