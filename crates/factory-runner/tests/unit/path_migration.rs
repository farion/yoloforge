use super::*;
#[path = "migrated_commands.rs"]
mod commands;
use axum::{
    routing::{get, post},
    Json, Router,
};
use clap::Parser;
use factory_core::ProjectId;
use serde_json::{json, Value};

#[test]
fn collisions_are_stable_across_concurrent_allocators() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let ids = [
        "abcd1234-0000-4000-8000-000000000001",
        "abcd1234-0000-4000-8000-000000000002",
    ];
    let names = std::thread::scope(|s| {
        let tasks = (0..8)
            .map(|i| {
                let root = temp.path();
                s.spawn(move || paths::reserve(root, ids[i % 2]).unwrap())
            })
            .collect::<Vec<_>>();
        tasks
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_ne!(names[0], names[1]);
    for (i, name) in names.iter().enumerate() {
        assert_eq!(*name, paths::reserve(temp.path(), ids[i % 2])?);
        assert!(name.len() <= 10);
    }
    Ok(())
}

#[tokio::test]
async fn both_layouts_resume_with_real_git_and_session_data() -> Result<()> {
    for legacy in [true, false] {
        let temp = tempfile::tempdir()?;
        let runner = RunnerId::new();
        let project = ProjectId::new();
        let stream = StreamId::new();
        let args = Args::parse_from(["runner", "--id", &runner.to_string(), "--name", "test"]);
        let parent = temp.path().join(runner.to_string());
        let root = temp.path().join("yf/r/abcdef12");
        fs::create_dir_all(&root)?;
        fs::create_dir_all(&parent)?;
        let root = root.canonicalize()?;
        let parent = parent.canonicalize()?;
        let old = parent.join(if legacy {
            format!("workspaces-{runner}")
        } else {
            "w".into()
        });
        let repo = old.join(".project-sync").join(project.to_string());
        let main = old.join(".project-main").join(project.to_string());
        let intent = old.join(stream.to_string().replace('-', ""));
        fs::create_dir_all(&repo)?;
        git(&repo, &["init", "--bare", "-b", "main"])?;
        git(
            &repo,
            &[
                "worktree",
                "add",
                "--orphan",
                "-b",
                "fixture",
                &git_path(&main)?,
            ],
        )?;
        fs::write(main.join("tracked"), "initial")?;
        git(&main, &["add", "tracked"])?;
        git(
            &main,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "fixture",
            ],
        )?;
        let commit = git(&main, &["rev-parse", "HEAD"])?;
        git(
            &repo,
            &["worktree", "add", "--detach", &git_path(&intent)?, &commit],
        )?;
        fs::write(main.join("tracked"), "staged")?;
        git(&main, &["add", "tracked"])?;
        fs::write(main.join("tracked"), "unstaged")?;
        fs::write(intent.join("untracked"), "local")?;
        let runtime = parent.join(format!("opencode-{runner}/data/opencode"));
        fs::create_dir_all(&runtime)?;
        fs::write(runtime.join("opencode.db"), "native data")?;
        let journal = Journal::open(&parent.join("runner.sqlite3"), &args.server, runner)?;
        let command = commands::record(&journal, runner, project, stream, &repo, &intent, &commit)?;
        journal.db.execute(
            "INSERT INTO repositories VALUES(?1,?2,'source','main',0,1,1,1)",
            [
                repo.to_str().unwrap(),
                repo.parent().unwrap().to_str().unwrap(),
            ],
        )?;
        let plan = Plan::discover(&root, &parent, &parent, runner, true)?;
        replace_private(&root.join(".relocate.json"), &serde_json::to_vec(&plan)?)?;
        let (from, to) = &plan.moves[0];
        fs::create_dir_all(to.parent().unwrap())?;
        fs::rename(from, to)?;
        for _ in 0..2 {
            migrate(&journal, runner, &root, &parent, &parent, &args, true)?;
        }
        let checkout = paths::main(&root, project)?;
        let worktree = paths::intent(&root, &stream.to_string())?;
        let cache = crate::project_sync::repo(&root, project)?;
        commands::reopen(&journal, &root, &command, &checkout, &worktree)?;
        assert!(!old.exists());
        assert_eq!(git(&checkout, &["rev-parse", "HEAD"])?, commit);
        assert_eq!(git(&checkout, &["show", ":tracked"])?, "staged");
        assert_eq!(fs::read_to_string(checkout.join("tracked"))?, "unstaged");
        assert_eq!(fs::read_to_string(worktree.join("untracked"))?, "local");
        assert_eq!(crate::workspace::common_dir(&worktree)?, cache);
        assert_eq!(paths::project(&root, &cache)?, Some(project));
        assert_eq!(
            journal
                .db
                .query_row("SELECT path FROM repositories", [], |r| r
                    .get::<_, String>(0))?,
            cache.to_str().unwrap()
        );
        assert!(journal
            .db
            .execute("UPDATE repositories SET path='foreign'", [])
            .is_err());
        assert_eq!(
            fs::read_to_string(root.join("o/data/opencode/opencode.db"))?,
            "native data"
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
        let page =
            json!({"data":[{"id":"ses_1","location":{"directory":main}}],"cursor":{"next":null}});
        let app = Router::new()
            .route("/api/session", get(move || async move { Json(page) }))
            .route(
                "/api/session/ses_1/move",
                post(move |Json(body): Json<Value>| async move {
                    send.send(body).unwrap();
                    axum::http::StatusCode::NO_CONTENT
                }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let registration = root.join("o/registration.json");
        replace_private(
            &registration,
            &serde_json::to_vec(&json!({"url":url,"password":"p"}))?,
        )?;
        let client = factory_opencode::OpenCodeClient::from_registration(&registration)?;
        References::sessions(&root.join("o"), &client).await?;
        References::sessions(&root.join("o"), &client).await?;
        assert_eq!(receive.try_recv()?, json!({"directory":checkout}));
        assert!(receive.try_recv().is_err());
        server.abort();
    }
    Ok(())
}
