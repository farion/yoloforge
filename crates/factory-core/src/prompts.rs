//! Build-time inclusion of the workspace's Markdown prompt sources.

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
    embedded_prompt!("implementer/worktree.md", prompt = prompt, profile = details, git = git)
}

/// Select the handoff policy before submission, rather than asking the agent
/// to infer the session's operating mode from contradictory instructions.
pub fn implementer_handoff(manual_turn: bool) -> String {
    let policy = if manual_turn {
        embedded_prompt!("implementer/manual-handoff.md")
    } else {
        embedded_prompt!("implementer/factory-handoff.md")
    };
    format!("{policy}\n{}", embedded_prompt!("implementer/handoff-result.md"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn implementer_omits_empty_profile_and_preserves_user_request() {
        let profile = crate::ExecutionProfile::default();
        let prompt = super::implementer_prompt("Bitte diskutieren.\n", &profile, "Keine Tags.");
        assert!(prompt.starts_with("Bitte diskutieren.\n"));
        assert!(!prompt.contains("Project execution profile:"));
        assert!(!prompt.contains("Toolchain:"));
        assert!(!prompt.contains("Start command:"));
        assert!(!prompt.contains("Test command:"));
        assert!(prompt.contains("Keine Tags."));
        assert!(prompt.contains("question-Tool"));
        assert!(!prompt.contains("factory_handoff"));
    }

    #[test]
    fn implementer_includes_only_configured_profile_fields() {
        let mut profile = crate::ExecutionProfile::default();
        profile.toolchain = "Rust 2021".into();
        profile.start_command = " \n ".into();
        profile.test_command = "cargo test".into();
        let prompt = super::implementer_prompt("Auftrag", &profile, "Keine Tags.");
        assert!(prompt.contains("\n\nProject execution profile:\nToolchain: Rust 2021\nTest command: cargo test"));
        assert!(!prompt.contains("Start command:"));
    }

    #[test]
    fn implementer_handoff_separates_automatic_and_manual_policies() {
        let automatic = super::implementer_handoff(false);
        let manual = super::implementer_handoff(true);
        assert!(automatic.contains("Bei abgeschlossenem Implementierungsauftrag"));
        assert!(!automatic.contains("manuell"));
        assert!(manual.contains("nur auf ausdrücklichen"));
        assert!(manual.contains("delegiertem Workflow-Abschluss"));
        assert!(!manual.contains("Bei abgeschlossenem Implementierungsauftrag"));
        for prompt in [automatic, manual] {
            assert!(prompt.starts_with("\nFactory workflow handoff:"));
            assert!(prompt.contains("Nach bestätigter Übergabe"));
            assert!(prompt.contains("Bei Ablehnung"));
            assert!(prompt.contains("kein Deployment"));
        }
    }

    #[test]
    fn removes_only_the_final_file_line_ending() {
        for (text, expected) in [
            ("", ""),
            ("\n", ""),
            ("\r\n", ""),
            ("ä", "ä"),
            ("ä\n", "ä"),
            ("ä\r\n", "ä"),
            ("prompt \n\n", "prompt \n"),
            ("prompt\r", "prompt\r"),
        ] {
            assert_eq!(super::without_file_newline(text), expected);
        }
    }

    #[test]
    fn preserves_leading_and_interpolated_whitespace() {
        assert_eq!(
            embedded_prompt!("orchestrator/attachment-names.md", files = "{files}\n\n"),
            "\nAttached task files: {files}\n\n"
        );
        assert!(embedded_prompt!("implementer/recover-runner-reboot.md").starts_with("\n\n"));
        assert!(!crate::INTENT_RECOVERY_PROMPT.ends_with('\n'));
    }
}
