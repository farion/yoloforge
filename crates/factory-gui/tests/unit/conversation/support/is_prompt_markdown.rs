#[cfg(test)]
fn is_prompt_markdown(text: &str) -> bool {
    text.len() <= MAX_MARKDOWN_BYTES && has_markdown_formatting(text, true)
}
