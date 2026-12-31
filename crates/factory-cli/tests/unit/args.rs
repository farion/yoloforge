use super::*;
use clap::CommandFactory;

#[test]
fn current_cli_name_and_defaults_are_preserved() {
    assert_eq!(Args::command().get_name(), "yoloforge");
    let args = Args::try_parse_from(["yoloforge"]).unwrap();
    assert_eq!(args.server, "http://127.0.0.1:7432");
    assert!(!args.snapshot);
    assert!(args.before.is_none());
    assert!(args.command.is_none());
}

#[test]
fn snapshot_remains_a_current_cli_option() {
    let args = Args::try_parse_from([
        "yoloforge",
        "--server",
        "http://127.0.0.1:7433",
        "--snapshot",
    ])
    .unwrap();
    assert_eq!(args.server, "http://127.0.0.1:7433");
    assert!(args.snapshot);
    assert!(args.command.is_none());
}

#[test]
fn current_project_commands_keep_global_pagination_and_server_options() {
    let args = Args::try_parse_from([
        "yoloforge",
        "project",
        "list",
        "--server",
        "http://127.0.0.1:7433",
        "--before",
        "cursor",
    ])
    .unwrap();
    assert_eq!(args.server, "http://127.0.0.1:7433");
    assert_eq!(args.before.as_deref(), Some("cursor"));
    assert!(matches!(
        args.command,
        Some(commands::Command::Project {
            command: commands::ProjectCommand::List,
        })
    ));
}
