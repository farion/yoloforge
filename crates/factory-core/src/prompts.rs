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

#[cfg(test)]
mod tests {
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
