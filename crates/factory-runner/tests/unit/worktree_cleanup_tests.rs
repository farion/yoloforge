use super::*;
#[path = "worktree_cleanup_retry_tests.rs"]
mod retries;

#[test]
fn housekeeping_has_no_idle_timer_and_only_retries_concrete_failures() {
    use CleanupStep as Step;
    assert_eq!(retry_delay(&Ok(Step::Empty)),None);
    assert_eq!(retry_delay(&Ok(Step::Completed)),None);
    assert_eq!(retry_delay(&Ok(Step::Busy(StreamId::new()))),None);
    assert_eq!(retry_delay(&Ok(Step::Deferred("failed-worktree".into()))),Some(Duration::from_secs(30)));
    assert_eq!(retry_delay(&Err(anyhow::anyhow!("Filesystem access denied"))),Some(Duration::from_secs(30)));
}
use clap::Parser;

fn cleanup_decisions(input:&serde_json::Value,allowed:bool)->serde_json::Value {
    if let Some(candidates)=input.as_array() {serde_json::json!(vec![allowed;candidates.len()])}
    else {serde_json::json!(allowed)}
}

#[tokio::test]
async fn historical_denied_worktrees_are_checked_in_one_batch_not_one_request_each() {
    use axum::{routing::post,Router,Json};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let f=fixture();
    for _ in 0..12 {
        let stream=StreamId::new();
        let path=f.root.join(stream.to_string().replace('-',""));
        git_bulk(&f.repository,&["worktree","add","-b",&format!("factory/{stream}"),
            &git_path(&path).unwrap(),&f.head]).unwrap();
    }
    let calls=Arc::new(AtomicUsize::new(0));
    let count=calls.clone();
    let router=Router::new().route("/v1/runners/{runner}/worktree-cleanups/check",post(
        move |Json(input):Json<Vec<Candidate>>| {
            count.fetch_add(1,Ordering::SeqCst);
            assert_eq!(input.len(),13);
            async move {Json(vec![false;input.len()])}
        }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let runner=RunnerId::new();
    let args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",f.root.to_str().unwrap()]);
    let client=FactoryClient::new(&url,&"t".repeat(32)).unwrap();
    let result=step(&client,&f.journal,&args,RegistrationId::new(),&mut VecDeque::new(),
        &crate::health::Health::default(),&BTreeMap::new()).await.unwrap();
    assert!(matches!(result,CleanupStep::Empty));
    assert_eq!(calls.load(Ordering::SeqCst),1);
    assert!(f.worktree.path.exists());
    server.abort();
}

#[tokio::test]
async fn claimed_worktrees_wait_for_their_claim_release_without_rechecking_the_factory() {
    use axum::{routing::post,Router,Json};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let f=fixture();
    let calls=Arc::new(AtomicUsize::new(0));
    let entered=Arc::new(tokio::sync::Notify::new());
    let router=Router::new().route("/v1/runners/{runner}/worktree-cleanups/check",post({
        let (calls,entered)=(calls.clone(),entered.clone());
        move |Json(input):Json<serde_json::Value>| {
            calls.fetch_add(1,Ordering::SeqCst);
            entered.notify_one();
            async move {Json(cleanup_decisions(&input,false))}
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let runner=RunnerId::new();
    let args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",f.root.to_str().unwrap()]);
    let client=FactoryClient::new(&url,&"t".repeat(32)).unwrap();
    let (_wake,changes)=tokio::sync::watch::channel(None);
    let health=crate::health::Health::default();
    let lane=f.journal.maintenance_lane().unwrap();
    let claim=f.journal.claim(Some(f.worktree.candidate.stream),CommandId::new()).unwrap();
    let consumer=run(&client,&lane,&args,RegistrationId::new(),&health,changes);
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(3),async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(calls.load(Ordering::SeqCst),0);
            drop(f.journal.claim(Some(StreamId::new()),CommandId::new()).unwrap());
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(calls.load(Ordering::SeqCst),0,"Unrelated claim releases do not recheck worktrees");
            drop(claim);
            entered.notified().await;
            assert_eq!(calls.load(Ordering::SeqCst),1,"Releasing the actual stream resumes cleanup immediately");
            assert!(f.worktree.path.exists());
        })=>result.unwrap(),
    }
    server.abort();
}

#[tokio::test]
async fn cleanup_waits_for_command_changes_and_ignores_unrelated_journal_writes() {
    use axum::{routing::post,Router,Json};
    use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
    let f=fixture();
    let calls=Arc::new(AtomicUsize::new(0));
    let entered=Arc::new(tokio::sync::Notify::new());
    let router=Router::new().route("/v1/runners/{runner}/worktree-cleanups/check",post({
        let (calls,entered)=(calls.clone(),entered.clone());
        move |Json(input):Json<serde_json::Value>| {
            calls.fetch_add(1,Ordering::SeqCst);
            entered.notify_one();
            async move {Json(cleanup_decisions(&input,false))}
        }
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let runner=RunnerId::new();
    let args=Args::parse_from(["runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",f.root.to_str().unwrap()]);
    let client=FactoryClient::new(&url,&"t".repeat(32)).unwrap();
    let (wake,changes)=tokio::sync::watch::channel(None);
    let health=crate::health::Health::default();
    let consumer=run(&client,&f.journal,&args,RegistrationId::new(),&health,changes);
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(3),async {
            entered.notified().await;
            f.journal.changed().notify_waiters();
            tokio::time::sleep(Duration::from_millis(40)).await;
            assert_eq!(calls.load(Ordering::SeqCst),1);
            wake.send(Some(1)).unwrap();
            entered.notified().await;
            assert_eq!(calls.load(Ordering::SeqCst),2);
            assert!(f.worktree.path.exists());
        })=>result.unwrap(),
    }
    server.abort();
}

struct Fixture {
    _directory: tempfile::TempDir,
    root: PathBuf,
    repository: PathBuf,
    journal: Journal,
    worktree: Worktree,
    head: String,
}

fn fixture() -> Fixture {
    let directory=tempfile::tempdir().unwrap();
    let root=directory.path().canonicalize().unwrap();
    let project=ProjectId::new();
    let repository=root.join(".project-sync").join(project.to_string());
    fs::create_dir_all(&repository).unwrap();
    git(&repository,&["init","--bare"]).unwrap();
    let tree=git(&repository,&["mktree"]).unwrap();
    let head=git_env(&repository,&["commit-tree",&tree,"-m","base"],&[
        ("GIT_AUTHOR_NAME","Test"),("GIT_AUTHOR_EMAIL","test@example.invalid"),
        ("GIT_COMMITTER_NAME","Test"),("GIT_COMMITTER_EMAIL","test@example.invalid"),
    ]).unwrap();
    git(&repository,&["update-ref","refs/heads/main",&head]).unwrap();
    let stream=StreamId::new();
    let key=stream.to_string();
    let path=root.join(key.replace('-',""));
    git_bulk(&repository,&["worktree","add","-b",&format!("factory/{key}"),
        &git_path(&path).unwrap(),&head]).unwrap();
    let journal=Journal::open(&root.join("runner.sqlite3"),"http://factory.invalid",RunnerId::new()).unwrap();
    Fixture {worktree:Worktree {candidate:Candidate {project,stream,epoch:1},
        repository:repository.clone(),path,key},_directory:directory,root,repository,journal,head}
}

#[test]
fn identity_accepts_only_runner_intent_branches_and_exact_owned_paths() {
    let stream=StreamId::new();
    for epoch in [1,2,100] {
        let key=if epoch==1 {stream.to_string()} else {format!("{stream}-epoch-{epoch}")};
        let (_,got,parsed)=identity(&format!("factory/{key}")).unwrap();
        assert_eq!(got,epoch);
        assert_eq!(parsed,key);
        let root=Path::new("/runner");
        assert!(managed_path(root,&root.join(&key),&key).unwrap());
        for path in [root.join(".project-main").join(stream.to_string()),
            root.join("personal"),root.join("nested").join(&key)] {
            assert!(!managed_path(root,&path,&key).unwrap());
        }
    }
    for branch in ["main","chat-existing-checkout","factory/not-a-stream",
        &format!("factory/{stream}-epoch-0"),&format!("factory/{stream}-epoch-1"),
        &format!("factory/{stream}-epoch-02")] {
        assert!(identity(branch).is_none(),"{branch}");
    }
}

#[test]
fn orphan_discovery_and_restart_cleanup_leave_main_and_personal_worktrees_untouched() {
    let f=fixture();
    let main=f.root.join(".project-main").join(f.worktree.candidate.project.to_string());
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    git_bulk(&f.repository,&["worktree","add","--detach",&git_path(&main).unwrap(),&f.head]).unwrap();
    let personal=f.root.join("personal");
    git_bulk(&f.repository,&["worktree","add","-b","feature",&git_path(&personal).unwrap(),&f.head]).unwrap();
    assert_eq!(discover(&f.journal,&f.root).unwrap().len(),1,"No local command/plan is needed for historical discovery");
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!f.worktree.path.exists());
    assert!(discover(&f.journal,&f.root).unwrap().is_empty());
    assert!(main.join(".git").is_file());
    assert!(personal.join(".git").is_file());
    assert_eq!(git(&f.repository,&["rev-parse","main"]).unwrap(),f.head);
    assert!(git(&f.repository,&["for-each-ref","refs/yoloforge/workspace-results"]).unwrap().is_empty(),
        "Clean worktrees need no extra snapshots");
}

#[test]
fn dirty_terminal_results_keep_commits_staged_work_and_untracked_files_reachable() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join("file"),"committed").unwrap();
    git(path,&["add","file"]).unwrap();
    let tree=git(path,&["write-tree"]).unwrap();
    let committed=snapshot(path,&tree,&f.head).unwrap();
    git(path,&["reset","--soft",&committed]).unwrap();
    fs::write(path.join("file"),"staged").unwrap();
    git(path,&["add","file"]).unwrap();
    fs::write(path.join("file"),"working").unwrap();
    fs::write(path.join("untracked"),"draft").unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(git(&f.repository,&["rev-parse",&format!("factory/{}",f.worktree.key)]).unwrap(),committed);
    assert_eq!(git(&f.repository,&["rev-parse","main"]).unwrap(),f.head,"Drafts are not published");
    let results=git(&f.repository,&["for-each-ref","--format=%(objectname)",
        &format!("refs/yoloforge/workspace-results/{}",f.worktree.key)]).unwrap();
    assert_eq!(results.lines().count(),2);
    let contents:Vec<_>=results.lines().map(|oid|
        git(&f.repository,&["show",&format!("{oid}:file")]).unwrap()).collect();
    assert!(contents.contains(&"staged".to_string()));
    assert!(contents.contains(&"working".to_string()));
    assert!(results.lines().any(|oid|
        git(&f.repository,&["show",&format!("{oid}:untracked")]).ok().as_deref()==Some("draft")));
}

fn retained(f:&Fixture,name:&str)->String {
    fs::read_dir(f.root.join(".retained")).unwrap().find_map(|dir|
        fs::read_to_string(dir.unwrap().path().join(name)).ok()).unwrap_or_else(||panic!("Missing {name}"))
}

#[test]
fn ignored_user_files_and_foreign_input_folders_are_moved_outside_git() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join(".gitignore"),"secret\n").unwrap();
    fs::write(path.join("secret"),"private").unwrap();
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/foreign"),"preserve").unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(retained(&f,"secret"),"private");
    assert_eq!(retained(&f,".factory-inputs/foreign"),"preserve");
    let oid=git(&f.repository,&["for-each-ref","--format=%(objectname)","refs/yoloforge/workspace-results"]).unwrap();
    assert_eq!(git(&f.repository,&["ls-tree","-r","--name-only",&oid]).unwrap(),".gitignore");
}

#[test]
fn interruption_after_result_pinning_is_idempotent() {
    let f=fixture();
    fs::write(f.worktree.path.join("draft"),"preserve").unwrap();
    let tree=working_tree(&f.worktree.path,&f.root).unwrap();
    let oid=snapshot(&f.worktree.path,&tree,&f.head).unwrap();
    let reference=format!("refs/yoloforge/workspace-results/{}/{oid}",f.worktree.key);
    git(&f.repository,&["update-ref",&reference,&oid]).unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert_eq!(git(&f.repository,&["for-each-ref","--format=%(objectname)",
        &format!("refs/yoloforge/workspace-results/{}",f.worktree.key)]).unwrap(),oid);
    assert_eq!(git(&f.repository,&["show",&format!("{reference}:draft")]).unwrap(),"preserve");
}

#[test]
fn generated_ignored_build_outputs_are_removed_but_unknown_ignored_files_are_preserved() {
    let f=fixture();
    let path=&f.worktree.path;
    for (name,manifest) in [("target","Cargo.toml"),(".test-toolchain","Cargo.toml"),("android/.gradle","android/settings.gradle.kts"),
        ("android/app/build","android/app/build.gradle.kts"),("node_modules","package.json"),
        ("scripts/__pycache__","scripts/tool.py")] {
        let manifest=path.join(manifest);
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(manifest,"manifest").unwrap();
        fs::create_dir_all(path.join(name)).unwrap();
        fs::write(path.join(name).join(if name.ends_with("__pycache__") {"tool.pyc"} else {"artifact"}),"generated").unwrap();
    }
    fs::write(path.join(".gitignore"),"target/\n.test-toolchain/\n.gradle/\nbuild/\nnode_modules/\n__pycache__/\n.env\n").unwrap();
    fs::write(path.join(".env"),"private").unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert_eq!(retained(&f,".env"),"private");
    let dest=fs::read_dir(f.root.join(".retained")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(fs::read_dir(dest).unwrap().count(),1);
    assert!(!path.exists());
}

#[test]
fn kotlin_build_caches_allow_cleanup_for_directory_and_sessions_only_ignore_rules() {
    for manifest in ["settings.gradle","settings.gradle.kts","build.gradle","build.gradle.kts"] {
        for ignored in ["android/.kotlin/","android/.kotlin/sessions/"] {
            let f=fixture();
            let path=&f.worktree.path;
            fs::create_dir_all(path.join("android/.kotlin/sessions")).unwrap();
            fs::write(path.join("android").join(manifest),"// Gradle project").unwrap();
            fs::write(path.join(".gitignore"),format!("{ignored}\n.env\n")).unwrap();
            fs::write(path.join("android/.kotlin/sessions/kotlin-compiler.salive"),"generated").unwrap();
            fs::write(path.join(".env"),"private").unwrap();
            retire(&f.journal,&f.root,&f.worktree).unwrap();
            assert_eq!(retained(&f,".env"),"private");
            let dest=fs::read_dir(f.root.join(".retained")).unwrap().next().unwrap().unwrap().path();
            assert!(!dest.join("android").exists(),"{manifest}: {ignored}");
            assert!(!path.exists(),"{manifest}: {ignored}");
        }
    }
}

#[test]
fn kotlin_named_user_directories_and_sessions_outside_kotlin_remain_protected() {
    for (directory,manifest,ignored) in [
        ("android/.kotlin/sessions",None,"android/.kotlin/"),
        ("android/.kotlin/sessions",None,"android/.kotlin/sessions/"),
        ("android/sessions",Some("android/settings.gradle.kts"),"android/sessions/"),
        ("android/.kotlin/notes",Some("android/settings.gradle.kts"),"android/.kotlin/sessions/"),
    ] {
        let f=fixture();
        let path=&f.worktree.path;
        fs::create_dir_all(path.join(directory)).unwrap();
        if let Some(manifest)=manifest {fs::write(path.join(manifest),"// Gradle project").unwrap();}
        fs::write(path.join(".gitignore"),format!("{ignored}\n")).unwrap();
        fs::write(path.join(directory).join("user-notes"),"preserve").unwrap();
        cleanup_generated(path).unwrap();
        assert_eq!(fs::read_to_string(path.join(directory).join("user-notes")).unwrap(),"preserve");
    }
}

#[test]
fn unknown_pycache_content_and_unconfigured_output_names_are_not_disposable() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join(".gitignore"),"target/\n__pycache__/\n").unwrap();
    for name in ["target","__pycache__"] {
        fs::create_dir(path.join(name)).unwrap();
        fs::write(path.join(name).join("user-notes"),"preserve").unwrap();
    }
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    for name in ["target","__pycache__"] {
        assert_eq!(retained(&f,&format!("{name}/user-notes")),"preserve");
    }
}

#[test]
fn locked_worktree_keeps_generated_files_until_git_releases_it() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join(".gitignore"),"target/\n").unwrap();
    fs::write(path.join("Cargo.toml"),"").unwrap();
    fs::create_dir(path.join("target")).unwrap();
    fs::write(path.join("target/output"),"busy").unwrap();
    git(&f.repository,&["worktree","lock","--reason","initializing","--",&git_path(path).unwrap()]).unwrap();
    let error=retire(&f.journal,&f.root,&f.worktree).unwrap_err();
    assert!(error.to_string().contains("Git-Worktree gesperrt"));
    assert!(path.join("target/output").is_file());
}

#[test]
fn empty_unregistered_directory_retires_without_removing_replacement_files() {
    let f=fixture();
    let path=&f.worktree.path;
    git_bulk(&f.repository,&["worktree","remove","--",&git_path(path).unwrap()]).unwrap();
    fs::create_dir(path).unwrap();
    let file=path.join("keep.txt");
    fs::write(&file,"keep").unwrap();
    assert!(retire(&f.journal,&f.root,&f.worktree).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(),"keep");
    fs::remove_file(file).unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!path.exists());
}

#[test]
fn missing_directory_cleanup_and_journal_retirement_survive_restart() {
    let f=fixture();
    let plan=crate::workspace::Plan {
        spec:serde_json::from_value(serde_json::json!({
            "project_id":f.worktree.candidate.project,
            "branch":format!("factory/{}",f.worktree.key),"base_branch":"main",
        })).unwrap(),
        repository:f.repository.clone(),common_dir:f.repository.clone(),
        path:f.worktree.path.clone(),commit:f.head.clone(),ready:true,
    };
    f.journal.save_workspace_plan(&f.worktree.key,&plan).unwrap();
    fs::remove_dir_all(&f.worktree.path).unwrap();
    assert_eq!(discover(&f.journal,&f.root).unwrap().len(),1);
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!f.journal.workspace_plan(&f.worktree.key).unwrap().unwrap().ready);
    assert!(discover(&f.journal,&f.root).unwrap().is_empty());
}

#[test]
fn journaled_mapped_repository_and_previous_workspace_root_retire_only_the_owned_worktree() {
    let f=fixture();
    git_bulk(&f.repository,&["worktree","remove",&git_path(&f.worktree.path).unwrap()]).unwrap();
    let external=tempfile::tempdir().unwrap();
    let checkout=external.path().canonicalize().unwrap();
    git(&checkout,&["init","-b","main"]).unwrap();
    crate::project_sync::fetch(&checkout,&f.repository,&f.head).unwrap();
    git(&checkout,&["update-ref","refs/heads/main",&f.head]).unwrap();
    git_bulk(&checkout,&["worktree","add","-b",&format!("factory/{}",f.worktree.key),
        &git_path(&f.worktree.path).unwrap(),&f.head]).unwrap();
    let common=crate::workspace::common_dir(&checkout).unwrap();
    let plan=crate::workspace::Plan {
        spec:serde_json::from_value(serde_json::json!({
            "project_id":f.worktree.candidate.project,
            "branch":format!("factory/{}",f.worktree.key),"base_branch":"main",
        })).unwrap(),
        repository:checkout.clone(),common_dir:common,path:f.worktree.path.clone(),commit:f.head.clone(),ready:true,
    };
    f.journal.save_workspace_plan(&f.worktree.key,&plan).unwrap();
    let new_root=f.root.join("new-workspace-root");
    fs::create_dir(&new_root).unwrap();
    let mut candidates=discover(&f.journal,&new_root).unwrap();
    assert_eq!(candidates.len(),1);
    retire(&f.journal,&new_root,&candidates.pop_front().unwrap()).unwrap();
    assert!(!f.worktree.path.exists());
    assert!(checkout.join(".git").is_dir(),"The user-mapped repository is not disposable");
    assert_eq!(git(&checkout,&["rev-parse","main"]).unwrap(),f.head);
}

#[test]
fn assumed_unchanged_files_are_not_silently_deleted_by_clean_status() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join("file"),"committed").unwrap();
    git(path,&["add","file"]).unwrap();
    let tree=git(path,&["write-tree"]).unwrap();
    let oid=snapshot(path,&tree,&f.head).unwrap();
    git(path,&["reset","--soft",&oid]).unwrap();
    git(path,&["update-index","--assume-unchanged","file"]).unwrap();
    fs::write(path.join("file"),"hidden edit").unwrap();
    assert!(git(path,&["status","--porcelain"]).unwrap().is_empty());
    assert!(retire(&f.journal,&f.root,&f.worktree).is_err());
    assert_eq!(fs::read_to_string(path.join("file")).unwrap(),"hidden edit");
}

#[test]
fn configured_filter_only_blocks_paths_it_transforms() {
    for staged in [false,true] {
        let f=fixture();
        let path=&f.worktree.path;
        fs::write(path.join(".gitattributes"),"*.bin filter=demo\n").unwrap();
        let draft=path.join(if cfg!(windows) {"draft with spaces.bin"} else {"draft\nwith spaces.bin"});
        fs::write(&draft,"original").unwrap();
        if staged {git(path,&["add","--all"]).unwrap();}
        git(path,&["config","filter.demo.clean","false"]).unwrap();
        let error=retire(&f.journal,&f.root,&f.worktree).unwrap_err().to_string();
        assert!(error.contains("demo") && error.contains("with spaces.bin"),"{error}");
        assert_eq!(fs::read_to_string(&draft).unwrap(),"original");
        fs::write(path.join(".gitattributes"),"*.other filter=demo\n").unwrap();
        retire(&f.journal,&f.root,&f.worktree).unwrap();
        assert!(!path.exists());
    }
}

#[test]
fn committed_inputs_survive_clean_retirement_on_the_original_branch() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/original"),"private").unwrap();
    git(path,&["add","--force",".factory-inputs"]).unwrap();
    let head=snapshot(path,&git(path,&["write-tree"]).unwrap(),&f.head).unwrap();
    git(path,&["reset","--soft",&head]).unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(git(&f.repository,&["show",&format!("factory/{}:.factory-inputs/original",f.worktree.key)]).unwrap(),"private");
    assert!(git(&f.repository,&["for-each-ref","refs/yoloforge/workspace-results"]).unwrap().is_empty());
}

#[test]
fn historical_build_outputs_and_mixed_directories_retire_in_one_pass() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join(".gitignore"),".build-cache/\ntarget/\nsources/*/build/*.log\nsources/*/build/*.png\n").unwrap();
    for file in [".build-cache/output","scripts/preflight.py","crates/factory-runner/Cargo.toml",
        "target/.rustc_info.json","sources/lisa/build/body.log",
        "sources/lisa/build/body.png","sources/lisa/build/source",".ruff_cache/.gitignore",
        ".ruff_cache/0.17.8/entry",".ruff_cache/CACHEDIR.TAG"] {
        fs::create_dir_all(path.join(file).parent().unwrap()).unwrap();
        fs::write(path.join(file),match file {
            ".ruff_cache/.gitignore"=>"*",
            ".ruff_cache/CACHEDIR.TAG"=>"Signature: 8a477f597d28d172789f06886806bc55\n",
            _=>"content",
        }).unwrap();
    }
    let old=discover(&f.journal,&f.root).unwrap().pop_front().unwrap();
    retire(&f.journal,&f.root,&old).unwrap();
    assert!(discover(&f.journal,&f.root).unwrap().is_empty());
    assert_eq!(retained(&f,"sources/lisa/build/body.png"),"content");
    let oid=git(&f.repository,&["for-each-ref","--format=%(objectname)","refs/yoloforge/workspace-results"]).unwrap();
    assert_eq!(git(&f.repository,&["ls-tree","-r","--name-only",&oid]).unwrap(),
        ".gitignore\ncrates/factory-runner/Cargo.toml\nscripts/preflight.py\nsources/lisa/build/source");
    for dir in fs::read_dir(f.root.join(".retained")).unwrap() {
        let dir=dir.unwrap().path();
        assert!(!dir.join("target").exists() && !dir.join(".ruff_cache").exists() && !dir.join(".build-cache").exists());
    }
}

#[test]
fn committed_inputs_do_not_block_unrelated_staged_and_unstaged_results() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/original"),"original").unwrap();
    git(path,&["add","--force",".factory-inputs"]).unwrap();
    let head=snapshot(path,&git(path,&["write-tree"]).unwrap(),&f.head).unwrap();
    git(path,&["reset","--soft",&head]).unwrap();
    fs::write(path.join("source"),"staged").unwrap();
    git(path,&["add","source"]).unwrap();
    fs::write(path.join("source"),"edited").unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    let refs=git(&f.repository,&["for-each-ref","--format=%(objectname)","refs/yoloforge/workspace-results"]).unwrap();
    let mut contents=Vec::new();
    for oid in refs.lines() {
        assert_eq!(git(&f.repository,&["ls-tree","-r","--name-only",oid]).unwrap(),"source");
        contents.push(git(&f.repository,&["show",&format!("{oid}:source")]).unwrap());
    }
    contents.sort();
    assert_eq!(contents,["edited","staged"]);
    assert!(!f.root.join(".retained").exists());
}

#[test]
fn ignored_factory_data_is_retained_automatically() {
    let f=fixture();
    let path=&f.worktree.path;
    fs::write(path.join(".gitignore"),".factory-data/\n").unwrap();
    let data=path.join(".factory-data");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("runner.sqlite3"),"private").unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(retained(&f,".factory-data/runner.sqlite3"),"private");
}

#[test]
fn staged_original_inputs_are_not_deleted_or_copied_into_result_snapshots() {
    let f=fixture();
    let inputs=f.worktree.path.join(".factory-inputs");
    fs::create_dir(&inputs).unwrap();
    fs::write(inputs.join("original"),"private").unwrap();
    git(&f.worktree.path,&["add","--force",".factory-inputs"]).unwrap();
    fs::write(inputs.join("original"),"edited").unwrap();
    retention::inputs(&f.worktree.path,true).unwrap();
    retire(&f.journal,&f.root,&f.worktree).unwrap();
    assert!(!f.worktree.path.exists());
    assert_eq!(fs::read_dir(f.root.join(".retained")).unwrap().count(),2);
    assert_eq!(retained(&f,"index/.factory-inputs/original"),"private");
    assert_eq!(retained(&f,".factory-inputs/original"),"edited");
    assert!(git(&f.repository,&["for-each-ref","refs/yoloforge/workspace-results"]).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn replaced_worktree_paths_are_never_removed() {
    let f=fixture();
    let outside=f.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"),"preserve").unwrap();
    fs::remove_file(f.worktree.path.join(".git")).unwrap();
    fs::remove_dir(&f.worktree.path).unwrap();
    std::os::unix::fs::symlink(&outside,&f.worktree.path).unwrap();
    assert!(retire(&f.journal,&f.root,&f.worktree).is_err());
    assert_eq!(fs::read_to_string(outside.join("file")).unwrap(),"preserve");
}

#[tokio::test]
async fn factory_denial_unavailability_and_local_stream_claims_never_delete_work() {
    use axum::{routing::post,Router,Json,http::StatusCode,response::IntoResponse};
    use std::sync::{Arc,atomic::{AtomicU8,Ordering}};
    let f=fixture();
    let allowed=Arc::new(AtomicU8::new(0));
    let state=allowed.clone();
    let router=Router::new().route("/v1/runners/{runner}/worktree-cleanups/check",post(
        move |Json(input):Json<serde_json::Value>| {let state=state.clone();async move {
            match state.load(Ordering::SeqCst) {
                2=>StatusCode::SERVICE_UNAVAILABLE.into_response(),
                value=>Json(cleanup_decisions(&input,value==1)).into_response(),
            }
        }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let runner=RunnerId::new();
    let args=Args::parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
        "--workspace-root",f.root.to_str().unwrap()]);
    let client=FactoryClient::new(&url,&"t".repeat(32)).unwrap();
    let reg=RegistrationId::new();
    let health=crate::health::Health::default();
    step(&client,&f.journal,&args,reg,&mut VecDeque::new(),&health,&BTreeMap::new()).await.unwrap();
    assert!(f.worktree.path.exists(),"Factory denied: active stream or Chat");
    allowed.store(2,Ordering::SeqCst);
    let failed=step(&client,&f.journal,&args,reg,&mut VecDeque::new(),&health,&BTreeMap::new()).await;
    assert_eq!(retry_delay(&failed),Some(Duration::from_secs(30)));
    assert!(!health.issues().is_empty(),"Failed cleanup remains visible and retryable");
    assert!(f.worktree.path.exists(),"No Factory connection never grants deletion");
    allowed.store(1,Ordering::SeqCst);
    let claim=f.journal.claim(Some(f.worktree.candidate.stream),CommandId::new()).unwrap();
    step(&client,&f.journal,&args,reg,&mut VecDeque::new(),&health,&BTreeMap::new()).await.unwrap();
    assert!(f.worktree.path.exists(),"Local execution still owns the stream");
    drop(claim);
    step(&client,&f.journal,&args,reg,&mut VecDeque::new(),&health,&BTreeMap::new()).await.unwrap();
    assert!(!f.worktree.path.exists());
    assert!(health.issues().is_empty());
    server.abort();
}
