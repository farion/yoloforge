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
        if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':' && bytes[2] == b'\\' {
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
mod tests {
    use super::*;

    #[test]
    fn windows_git_arguments_preserve_drive_unc_and_device_identities() {
        for (path, expected) in [
            (r"\\?\C:\Users\runneradmin\Temp\repo", "C:/Users/runneradmin/Temp/repo"),
            (r"\\?\UNC\server\share\Projekt Grüße", "//server/share/Projekt Grüße"),
            (r"C:\Users\runneradmin\Temp\repo", "C:/Users/runneradmin/Temp/repo"),
            (r"\\server\share\repo", "//server/share/repo"),
            (r"\\?\Volume{fixture}\repo", r"\\?\Volume{fixture}\repo"),
            (r"\\.\device", r"\\.\device"),
            ("C:/repo with spaces", "C:/repo with spaces"),
        ] {
            assert_eq!(windows_git_path(path), expected);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn unix_git_arguments_do_not_reinterpret_valid_backslashes() {
        assert_eq!(git_path(Path::new(r"/tmp/repo\name")).unwrap(), r"/tmp/repo\name");
    }
}
