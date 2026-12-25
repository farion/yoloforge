use super::*;
#[test]
fn publication_pins_review_and_quotes_paths_without_transporting_tokens() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    let p = Profile {
        host: "user@runner".into(),
        server: "http://127.0.0.1:7432".into(),
        journal: "/runner/journal".into(),
        opencode_registration: None,
    };
    let command = publication_command(
        &p,
        runner,
        id,
        "/config/it's hosting.json",
        "/private/operator token",
    )
    .unwrap();
    let args = command
        .get_args()
        .map(|v| v.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(args[0], "-T");
    let remote = args.last().unwrap();
    assert!(remote.contains(&format!("'--publish-review' '{}'", id)));
    assert!(remote.contains("'FACTORY_TOKEN_FILE=/private/operator token'"));
    assert!(remote.contains("'/config/it'\\''s hosting.json'"));
    assert!(!remote.contains("--fetch-repository") && !remote.contains("--open-session"));
    assert!(command
        .get_envs()
        .any(|(k, v)| k == "FACTORY_TOKEN" && v.is_none()));
}
#[test]
fn fetch_is_noninteractive_and_pins_the_prepared_command() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    let p = Profile {
        host: "user@runner".into(),
        server: "http://127.0.0.1:7432".into(),
        journal: "/private/runner journal".into(),
        opencode_registration: None,
    };
    let c = command_operation(&p, runner, id, true, true).unwrap();
    let args = c
        .get_args()
        .map(|s| s.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(args[0], "-T");
    let remote = args.last().unwrap();
    assert!(remote.contains(&format!("'--fetch-repository' '{}'", id)));
    assert!(!remote.contains("--open-session"));
    assert!(!remote.contains("--session-readiness"));
    assert!(remote.contains("'/private/runner journal'"));
}
#[test]
fn ssh_uses_exact_ids_and_quotes_remote_paths_without_passwords() {
    let runner = RunnerId::new();
    let id = CommandId::new();
    let mut p = Profile {
        host: "user@runner".into(),
        server: "http://127.0.0.1:7432".into(),
        journal: "/home/user/a 'quoted' journal; echo ignored".into(),
        opencode_registration: None,
    };
    let c = command(&p, runner, id).unwrap();
    let args = c
        .get_args()
        .map(|v| v.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(&args[..3], ["-t", "--", "user@runner"]);
    assert!(args[3].contains(&id.to_string()));
    assert!(args[3].contains("'\\''quoted'\\''"));
    let status = command_mode(&p, runner, id, true).unwrap();
    let status_args = status
        .get_args()
        .map(|s| s.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(
        &status_args[..5],
        ["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10"]
    );
    assert!(status_args
        .last()
        .unwrap()
        .contains("'--session-readiness'"));
    assert!(status_args.last().unwrap().contains(&id.to_string()));
    p.host = "-oProxyCommand=anything".into();
    assert!(command(&p, runner, id).is_err());
    assert!(quote("bad\npath").is_err());
}
