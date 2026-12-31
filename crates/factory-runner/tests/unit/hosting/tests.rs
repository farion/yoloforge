use super::*;
#[test]
fn automatic_publication_is_project_scoped_paused_and_ownership_fenced() {
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let stream = StreamId::new();
    let command = CommandId::new();
    let mut snapshot:factory_protocol::Snapshot=serde_json::from_value(json!({
        "protocol_version":1,"server_version":"fixture","boot_id":InstanceId::new(),"revision":0,"event_cursor":0,"runners":[],"tickets":[],
        "projects":[{"id":project,"name":"publication","repository":"/repo","base_branch":"main","revision":1,"created_unix_ms":1}],
        "streams":[{"id":stream,"project_id":project,"revision":1,"goal":"review","runner_id":runner,"ownership_epoch":1,"branch":"factory/review","ticket_ids":[],"status":"review","created_unix_ms":1}],
        "commands":[{"id":command,"stream_id":stream,"runner_id":runner,"ownership_epoch":1,"kind":"review_checkpoint","state":"succeeded","created_unix_ms":1,
            "result":{"review":{"checkpoint":CommandId::new(),"target_commit":"a".repeat(40),"candidate_commit":"b".repeat(40),"tree":"c".repeat(40),"image":"test","test_exit_code":0,"log_path":"/log",
                "removal":{"runtime":{"container_id":"d".repeat(64),"started_at":"fixture"},"daemon_id":"fixture","observed_unix_ms":1}}}}]
    })).unwrap();
    assert_eq!(candidates(&snapshot, runner, project), vec![command]);
    assert!(candidates(&snapshot, RunnerId::new(), project).is_empty());
    assert!(candidates(&snapshot, runner, ProjectId::new()).is_empty());
    snapshot.projects[0].paused = true;
    assert!(candidates(&snapshot, runner, project).is_empty());
    snapshot.projects[0].paused = false;
    snapshot.streams[0].ownership_epoch = 2;
    assert!(candidates(&snapshot, runner, project).is_empty());
    snapshot.streams[0].ownership_epoch = 1;
    if let Some(CommandOutput::Review { review }) = &mut snapshot.commands[0].result {
        review.test_exit_code = 1;
    }
    assert!(candidates(&snapshot, runner, project).is_empty());
}
use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use std::sync::{Arc, Mutex};
fn identity(repository: PathBuf) -> Identity {
    Identity {
        server: "http://factory".into(),
        runner: RunnerId::new(),
        review: CommandId::new(),
        destination: Destination {
            provider: Provider::Github,
            api_url: "https://api.github.com".into(),
            repository: "owner/repo".into(),
            git_remote: "git@github.com:owner/repo.git".into(),
        },
        repository,
        base: "main".into(),
        commit: "a".repeat(40),
        head: "yoloforge/review-test".into(),
    }
}
fn receipt(identity: Identity) -> Receipt {
    Receipt {
        request_id: RequestId::new(),
        identity,
        push_attempted: false,
        push_connection_failed: false,
        create_attempted: false,
        url: None,
    }
}
fn receipt_journal(path: &Path, identity: &Identity) -> crate::journal::Journal {
    let journal = crate::journal::Journal::open(path, &identity.server, identity.runner).unwrap();
    journal
        .receive(RunnerCommand {
            id: identity.review,
            stream_id: StreamId::new(),
            runner_id: identity.runner,
            intent_key: None,
            ownership_epoch: 1,
            kind: CommandKind::ReviewCheckpoint,
            state: CommandState::Pending,
            result: None,
            workspace_spec: None,
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1,
        })
        .unwrap();
    journal
}
#[test]
fn destination_validation_rejects_credentials_and_different_git_hosts_or_repositories() {
    let mut config = Config {
        provider: Provider::Github,
        api_url: "https://api.github.com".into(),
        repository: "owner/repo".into(),
        git_remote: "git@github.com:owner/repo.git".into(),
        token_file: "/private/token".into(),
    };
    validate(&config).unwrap();
    for remote in [
        "git@other.test:owner/repo.git",
        "git@github.com:other/repo.git",
        "https://user:secret@github.com/owner/repo.git",
        "-oProxyCommand=bad",
    ] {
        config.git_remote = remote.into();
        assert!(validate(&config).is_err());
    }
    config.git_remote = "https://github.com/owner/repo.git".into();
    config.api_url = "https://secret@api.github.com".into();
    assert!(validate(&config).is_err());
}
#[test]
fn pushed_candidate_reconciles_after_restart_and_never_overwrites_a_remote_writer() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let remote = dir.path().join("remote");
    std::fs::create_dir(&repo).unwrap();
    std::fs::create_dir(&remote).unwrap();
    git(&repo, &["init", "--initial-branch=main"]).unwrap();
    git(&remote, &["init", "--bare"]).unwrap();
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "first",
        ],
    )
    .unwrap();
    let commit = git(&repo, &["rev-parse", "HEAD"])
        .unwrap()
        .trim()
        .to_string();
    let mut i = identity(repo.clone());
    i.commit = commit.clone();
    i.destination.git_remote = remote.to_str().unwrap().into();
    let mut receipt = receipt(i);
    let journal_path = dir.path().join("runner.db");
    let journal = receipt_journal(&journal_path, &receipt.identity);
    push(&journal.db, &mut receipt).unwrap();
    drop(journal);
    let path = receipts::open(
        &journal_path,
        &receipt.identity.server,
        receipt.identity.runner,
    )
    .unwrap();
    let mut receipt = receipts::load(&path, receipt.identity.review)
        .unwrap()
        .unwrap();
    assert!(receipt.push_attempted);
    push(&path, &mut receipt).unwrap();
    assert_eq!(git(&repo, &["rev-parse", "HEAD"]).unwrap().trim(), commit);
    git(
        &repo,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "external",
        ],
    )
    .unwrap();
    let changed = git(&repo, &["rev-parse", "HEAD"])
        .unwrap()
        .trim()
        .to_string();
    git(
        &repo,
        &[
            "push",
            remote.to_str().unwrap(),
            &format!("{changed}:refs/heads/{}", receipt.identity.head),
        ],
    )
    .unwrap();
    assert!(push(&path, &mut receipt).is_err());
    assert_eq!(branch_tip(&receipt.identity).unwrap(), Some(changed));
}
#[derive(Clone)]
struct ApiState {
    i: Identity,
    counts: Arc<Mutex<(usize, bool)>>,
}
fn pull(i: &Identity) -> Value {
    json!({"html_url":format!("{}/owner/repo/pull/1",i.destination.api_url),"body":marker(i),"head":{"ref":i.head,"sha":i.commit,"repo":{"full_name":"owner/repo"}},"base":{"ref":i.base}})
}
async fn list(State(s): State<ApiState>) -> Json<Value> {
    let exists = s.counts.lock().unwrap().1;
    Json(if exists {
        json!([pull(&s.i)])
    } else {
        json!([])
    })
}
async fn create(State(s): State<ApiState>, Json(body): Json<Value>) -> StatusCode {
    assert_eq!(body["head"], s.i.head);
    assert_eq!(body["base"], s.i.base);
    assert!(body["body"].as_str().unwrap().contains(&marker(&s.i)));
    let mut state = s.counts.lock().unwrap();
    state.0 += 1;
    state.1 = true;
    StatusCode::INTERNAL_SERVER_ERROR
}
#[tokio::test]
async fn lost_pr_response_is_reconciled_without_a_duplicate_post_for_both_providers() {
    for provider in [Provider::Github, Provider::Forgejo] {
        let dir = tempfile::tempdir().unwrap();
        let journal_path = dir.path().join("runner.db");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut i = identity(dir.path().into());
        i.destination.api_url = format!("http://{}", listener.local_addr().unwrap());
        i.destination.provider = provider;
        let counts = Arc::new(Mutex::new((0, false)));
        let state = ApiState {
            i: i.clone(),
            counts: counts.clone(),
        };
        let app = Router::new()
            .route("/repos/owner/repo/pulls", get(list).post(create))
            .with_state(state);
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut receipt = receipt(i);
        let journal = receipt_journal(&journal_path, &receipt.identity);
        drop(journal);
        let path = receipts::open(
            &journal_path,
            &receipt.identity.server,
            receipt.identity.runner,
        )
        .unwrap();
        let http = reqwest::Client::new();
        assert!(publish_pull(&http, "test-token", &path, &mut receipt)
            .await
            .is_err());
        assert!(receipt.create_attempted);
        drop(path);
        let path = receipts::open(
            &journal_path,
            &receipt.identity.server,
            receipt.identity.runner,
        )
        .unwrap();
        let mut receipt = receipts::load(&path, receipt.identity.review)
            .unwrap()
            .unwrap();
        let url = publish_pull(&http, "test-token", &path, &mut receipt)
            .await
            .unwrap();
        assert!(url.ends_with("/owner/repo/pull/1"));
        assert_eq!(counts.lock().unwrap().0, 1);
        assert_eq!(
            publish_pull(&http, "test-token", &path, &mut receipt)
                .await
                .unwrap(),
            url
        );
        assert_eq!(counts.lock().unwrap().0, 1);
        receipt.url = None;
        counts.lock().unwrap().1 = false;
        assert!(publish_pull(&http, "test-token", &path, &mut receipt)
            .await
            .is_err());
        assert_eq!(counts.lock().unwrap().0, 1);
        server.abort();
    }
}
#[test]
fn pull_identity_rejects_changed_commits_and_foreign_provenance() {
    let i = identity("/repo".into());
    let mut value = pull(&i);
    value["html_url"] = json!("https://github.com/owner/repo/pull/1");
    assert!(match_pull(&i, &value).unwrap().is_some());
    value["head"]["sha"] = json!("b".repeat(40));
    assert!(match_pull(&i, &value).is_err());
    value["head"]["sha"] = json!(i.commit);
    value["body"] = json!("someone else's PR");
    assert!(match_pull(&i, &value).is_err());
}
