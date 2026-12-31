#[cfg(any(windows, test))]
use std::path::PathBuf;

/// Prefer Git's native interpreter on Windows, not System32's WSL launcher.
/// A WSL-only installation retains the normal PATH fallback.
pub fn background_bash() -> std::process::Command {
    #[cfg(windows)]
    if let Some(paths) = std::env::var_os("PATH") {
        if let Some(bash) = git_bash(std::env::split_paths(&paths)) {
            return crate::background_command(bash);
        }
    }
    crate::background_command("bash")
}

#[cfg(any(windows, test))]
fn git_bash(directories: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    for directory in directories {
        if !directory.join("git.exe").is_file() {
            continue;
        }
        if let Some(candidate) = [
            directory.join("bash.exe"),
            directory.join("../bin/bash.exe"),
            directory.join("../../bin/bash.exe"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
#[path = "../tests/unit/bash/tests.rs"]
mod tests;
