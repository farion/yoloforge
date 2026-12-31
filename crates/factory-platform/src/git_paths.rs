use anyhow::{Context, Result};
use std::{borrow::Cow, path::Path};

/// Keep canonical filesystem identities, but use Git-compatible Windows paths
/// when passing paths as arguments (not through a shell) to Git.
pub fn git_path(path: &Path) -> Result<Cow<'_, str>> {
    let text = path.to_str().context("Non-UTF8 Git path")?;
    #[cfg(windows)]
    return Ok(windows_git_path(text));
    #[cfg(not(windows))]
    Ok(Cow::Borrowed(text))
}

#[cfg(any(windows, test))]
fn windows_git_path(text: &str) -> Cow<'_, str> {
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        return format!("//{}", unc.replace('\\', "/")).into();
    }
    if let Some(verbatim) = text.strip_prefix(r"\\?\") {
        let bytes = verbatim.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\'
        {
            return verbatim.replace('\\', "/").into();
        }
        return Cow::Borrowed(text);
    }
    if text.starts_with(r"\\.\") {
        return Cow::Borrowed(text);
    }
    if text.contains('\\') {
        return text.replace('\\', "/").into();
    }
    Cow::Borrowed(text)
}

#[cfg(test)]
#[path = "../tests/unit/git_paths/tests.rs"]
mod tests;
