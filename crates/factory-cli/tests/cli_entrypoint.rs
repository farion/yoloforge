#[test]
fn only_the_current_cli_binary_is_exposed() {
    assert!(!env!("CARGO_BIN_EXE_yoloforge").is_empty());
    assert!(option_env!("CARGO_BIN_EXE_factory").is_none());
    assert!(
        option_env!("CARGO_BIN_EXE_factory-cli").is_none(),
        "src/main.rs must not become an automatically discovered binary"
    );
}

#[test]
fn current_cli_entrypoint_prints_help_without_connecting() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_yoloforge"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("Usage: yoloforge"));
    assert!(help.contains("--server"));
    assert!(help.contains("--snapshot"));
}
