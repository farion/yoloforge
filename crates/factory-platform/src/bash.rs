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
        if !directory.join("git.exe").is_file() { continue; }
        if let Some(candidate) = [directory.join("bash.exe"),
            directory.join("../bin/bash.exe"), directory.join("../../bin/bash.exe")]
            .into_iter().find(|path| path.is_file()) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_git_bash_precedes_a_wsl_launcher_and_respects_git_path_order() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let system = root.join("System32");
        let git = root.join("Git with spaces");
        let second = root.join("other");
        for path in [&system, &git.join("cmd"), &git.join("bin"), &second] {
            std::fs::create_dir_all(path).unwrap();
        }
        for path in [system.join("bash.exe"), git.join("cmd/git.exe"),
            git.join("bin/bash.exe"), second.join("git.exe"), second.join("bash.exe")] {
            std::fs::write(path, b"fixture").unwrap();
        }
        let chosen = git_bash([system.clone(), git.join("cmd"), second.clone()]).unwrap();
        assert_eq!(std::fs::canonicalize(chosen).unwrap(),
            std::fs::canonicalize(git.join("bin/bash.exe")).unwrap());
        assert_eq!(git_bash([second.clone(), git.join("cmd")]), Some(second.join("bash.exe")));
        assert_eq!(git_bash([system]), None, "A WSL launcher is not a native Git interpreter");
    }
}
