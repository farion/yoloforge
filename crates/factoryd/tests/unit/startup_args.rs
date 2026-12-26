use super::*;
use clap::{error::ErrorKind, CommandFactory};

#[test]
fn current_startup_defaults_are_preserved() {
    let args = Args::try_parse_from(["factoryd"]).unwrap();
    assert_eq!(args.listen, "127.0.0.1:7432".parse::<SocketAddr>().unwrap());
    assert_eq!(args.database, PathBuf::from(".factory-data/factory"));
    assert!(args.project_sync_root.is_none());
    assert!(!args.allow_container_network);
    assert!(args.push_config.is_none());
    assert!(args.claude_agent_config_dir.is_none());
}

#[test]
fn current_startup_configuration_is_preserved() {
    let args = Args::try_parse_from([
        "factoryd",
        "--listen",
        "0.0.0.0:7433",
        "--database",
        "state/factory",
        "--project-sync-root",
        "repositories",
        "--allow-container-network",
        "--push-config",
        "push.json",
        "--claude-agent-config-dir",
        "/claude",
    ])
    .unwrap();
    assert_eq!(args.listen, "0.0.0.0:7433".parse::<SocketAddr>().unwrap());
    assert_eq!(args.database, PathBuf::from("state/factory"));
    assert_eq!(args.project_sync_root, Some(PathBuf::from("repositories")));
    assert!(args.allow_container_network);
    assert_eq!(args.push_config, Some(PathBuf::from("push.json")));
    assert_eq!(args.claude_agent_config_dir, Some(PathBuf::from("/claude")));
}

#[test]
fn retired_storage_preflight_is_rejected_and_not_advertised() {
    for arguments in [
        vec!["factoryd", "--check-storage-migration"],
        vec![
            "factoryd",
            "--check-storage-migration",
            "--listen",
            "127.0.0.1:7433",
        ],
    ] {
        let error = Args::try_parse_from(arguments)
            .err()
            .expect("retired option accepted");
        assert_eq!(error.kind(), ErrorKind::UnknownArgument);
        assert!(error.to_string().contains("--check-storage-migration"));
    }
    assert!(!Args::command()
        .render_long_help()
        .to_string()
        .contains("check-storage-migration"));
}
