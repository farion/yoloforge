/// Conservative masking shared by process sources and diagnostic receivers.
pub fn redact_diagnostic(text: &str) -> String {
    redact(text, false)
}

/// Only the Git display stream knows that object IDs and refs are expected.
/// General process logs still mask opaque strings of the same length.
pub fn redact_git_output(text: &str) -> String {
    redact(text, true)
}

fn redact(text: &str, git: bool) -> String {
    let lower = text.to_ascii_lowercase();
    let sensitive = [
        "authorization",
        "bearer ",
        "password",
        "passwd",
        "secret",
        "token",
        "api_key",
        "apikey",
        "api-key",
        "private key",
        "credential",
        "cookie",
        "://",
    ];
    if sensitive.iter().any(|key| lower.contains(key))
        || text.contains('@')
        || text
            .split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '(' | ')' | ',' | ';'))
            .any(|word| {
                word.len() >= 32
                    && word.bytes().any(|byte| byte.is_ascii_alphanumeric())
                    && !(git && safe_git_identifier(word))
                    && !(word.len() == 36
                        && word.as_bytes()[8] == b'-'
                        && word.parse::<crate::RequestId>().is_ok())
            })
        || text.contains("-----BEGIN")
        || text.contains("-----END")
    {
        "[REDACTED: credential-bearing diagnostic]".into()
    } else {
        text.into()
    }
}

fn safe_git_identifier(word: &str) -> bool {
    let word = word.trim_matches(['[', ']']);
    let path = std::path::Path::new(word);
    crate::valid_git_oid(word)
        || word.split_once(':').is_some_and(|(source, target)| {
            crate::valid_git_oid(source.trim_start_matches('+')) && target.starts_with("refs/")
        })
        || word.starts_with("refs/")
        || path.is_absolute()
        || word.starts_with("./")
        || word.starts_with("../")
        || (word.as_bytes().get(1) == Some(&b':')
            && matches!(word.as_bytes().get(2), Some(b'\\' | b'/')))
        || word.starts_with("\\\\")
}
