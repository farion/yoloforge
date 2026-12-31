use super::*;

#[test]
fn windows_git_arguments_preserve_drive_unc_and_device_identities() {
    for (path, expected) in [
        (
            r"\\?\C:\Users\runneradmin\Temp\repo",
            "C:/Users/runneradmin/Temp/repo",
        ),
        (
            r"\\?\UNC\server\share\Projekt Grüße",
            "//server/share/Projekt Grüße",
        ),
        (
            r"C:\Users\runneradmin\Temp\repo",
            "C:/Users/runneradmin/Temp/repo",
        ),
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
    assert_eq!(
        git_path(Path::new(r"/tmp/repo\name")).unwrap(),
        r"/tmp/repo\name"
    );
}
