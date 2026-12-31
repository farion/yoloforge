use super::*;

#[cfg(windows)]
#[test]
fn background_tools_run_without_a_windows_console() {
    let output = background_command("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", r#"
            Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public class ConsoleProbe { [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow(); }';
            if ([ConsoleProbe]::GetConsoleWindow() -ne [IntPtr]::Zero) { exit 1 }
            'no-console'
        "#])
        .output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "no-console");
}

#[test]
fn publication_never_replaces_an_existing_directory() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("prepared");
    let target = root.path().join("project");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("user-work"), "keep").unwrap();
    assert!(rename_noreplace(&source, &target).is_err());
    assert_eq!(
        fs::read_to_string(target.join("user-work")).unwrap(),
        "keep"
    );
    fs::remove_file(target.join("user-work")).unwrap();
    fs::remove_dir(&target).unwrap();
    rename_noreplace(&source, &target).unwrap();
    assert!(target.is_dir());
}

#[test]
fn rooted_reads_reject_outside_files_and_directories() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let allowed = root.path().canonicalize().unwrap();
    fs::write(root.path().join("result"), b"result").unwrap();
    fs::write(outside.path().join("secret"), b"secret").unwrap();
    assert!(open_rooted(&root.path().join("result"), &[&allowed]).is_ok());
    assert!(open_rooted(&outside.path().join("secret"), &[&allowed]).is_err());
    assert!(open_rooted(root.path(), &[&allowed]).is_err());
}

#[test]
fn managed_directories_are_private_and_reusable() {
    let root = tempfile::tempdir().unwrap();
    let private = root.path().join("runtime");
    private_dir(&private).unwrap();
    private_dir(&private).unwrap();
    ensure_private(&private).unwrap();
}

#[test]
fn newly_created_secret_files_can_be_restricted_and_rechecked() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("secret");
    fs::write(&path, b"fixture").unwrap();
    private_file(&path).unwrap();
    ensure_private(&path).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"fixture");
}

#[test]
#[cfg(unix)]
fn existing_public_runtime_directories_are_rejected_not_silently_changed() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(private_dir(root.path()).is_err());
    assert_eq!(
        fs::metadata(root.path()).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
#[cfg(unix)]
fn explicitly_repairing_owned_runtime_permissions_preserves_contents() {
    use std::os::unix::fs::PermissionsExt;
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join("local");
    repair_private_dir(&directory).unwrap();
    let data = directory.join("runner.sqlite3");
    fs::write(&data, b"existing journal").unwrap();
    for mode in [0o755, 0o775] {
        fs::set_permissions(&directory, fs::Permissions::from_mode(mode)).unwrap();
        repair_private_dir(&directory).unwrap();
        assert_eq!(
            fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(fs::read(&data).unwrap(), b"existing journal");
    }
}

#[test]
#[cfg(unix)]
fn runtime_permission_repair_rejects_symlinks_without_changing_the_target() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o775)).unwrap();
    let link = parent.path().join("local");
    symlink(&target, &link).unwrap();
    assert!(repair_private_dir(&link).is_err());
    assert_eq!(
        fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o775
    );
}
