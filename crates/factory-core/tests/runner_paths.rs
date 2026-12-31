use factory_core::absolute_runner_path;

#[test]
fn runner_paths_accept_both_platforms_independently_of_the_validator_host() {
    for path in [
        r"C:\Users\reinh\.local\bin\uvx.exe",
        "C:/Users/reinh/.local/bin/uvx.exe",
        r"\\runner\tools\uvx.exe",
        r"\\?\C:\tools\uvx.exe",
        "/home/reinh/.local/bin/uvx",
    ] {
        assert!(absolute_runner_path(path), "{path}");
    }
}

#[test]
fn runner_paths_reject_relative_and_drive_relative_commands() {
    for path in [
        "",
        "uvx",
        "./uvx",
        "../bin/uvx",
        r"C:bin\uvx.exe",
        r"\bin\uvx.exe",
    ] {
        assert!(!absolute_runner_path(path), "{path}");
    }
}
