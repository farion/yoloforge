//! Return committed release-script results independently of deployment and its
//! execution lease. The Factory supplies durable pending jobs after reconnects,
//! upgrades and lost upload responses; a release script is never replayed here.
use super::*;
use factory_protocol::client::ClientError;

struct Captured {
    oid: String,
    bundle: Option<(tempfile::TempDir,PathBuf)>,
}

fn recorded_result(path: &Path, job: &ReturnJob) -> Result<Option<String>> {
    let oid=git(path,&["for-each-ref","--format=%(objectname)",
        &format!("refs/factory/release-results/{}",job.release)])?;
    if oid.is_empty() {return Ok(None);}
    ensure!(valid_git_oid(&oid),"Festgehaltenes Release-Ergebnis ist ungültig");
    Ok(Some(oid))
}

fn pin_result(path: &Path, job: &ReturnJob) -> Result<String> {
    let reference=format!("refs/factory/release-results/{}",job.release);
    if let Some(oid)=recorded_result(path,job)? {return Ok(oid);}
    let oid=git(path,&["rev-parse","--verify","HEAD"])?;
    ensure!(valid_git_oid(&oid),"Release-Ergebnis ist kein gültiger Commit");
    ensure!(git(path,&["merge-base","--is-ancestor",&job.base,&oid]).is_ok(),
        "Release-Ergebnis stammt nicht vom festgelegten Release-Ausgangscommit ab");
    // Create once, never replace an earlier successful capture after a lost
    // receipt or restart. This modifies no branch, index, working file or tag.
    if let Err(error)=git(path,&["update-ref",&reference,&oid,&"0".repeat(oid.len())]) {
        if let Some(pinned)=recorded_result(path,job)? {return Ok(pinned);}
        return Err(error);
    }
    Ok(oid)
}

pub(super) fn record_completed(job: &Job) -> Result<()> {
    let work=ReturnJob {release:job.run.id,project:job.run.project,
        base:job.run.checkout_commit.clone().context("Release-Ausgangscommit fehlt")?,status:Status::Succeeded};
    pin_result(Path::new(&job.checkout.path),&work).map(|_|())
}

fn capture(root: &Path, job: &ReturnJob) -> Result<Captured> {
    ensure!(valid_git_oid(&job.base),"Release-Ausgangscommit ist ungültig");
    let parent=root.join(".project-releases").join(job.project.to_string());
    let path=parent.join(job.release.to_string());
    // A Factory restart may have expired the execution lease after the script
    // completed. Recover only the separately pinned success result in that
    // case; never infer script success from the HEAD of a failed deployment.
    if job.status==Status::Failed && !path.exists() {
        return Ok(Captured {oid:job.base.clone(),bundle:None});
    }
    ensure!(path.is_dir(),
        "Erhaltener Release-Checkout fehlt im Runner: {}. Runner-Speicher und ursprünglichen Release-Runner prüfen",path.display());
    ensure!(path.canonicalize()?==path && path.join(".git").is_dir(),
        "Release-Checkout wurde verschoben oder ersetzt; vorhandene Dateien bleiben unverändert");
    let oid=if job.status==Status::Succeeded {pin_result(&path,job)?}
        else {recorded_result(&path,job)?.unwrap_or_else(||job.base.clone())};
    ensure!(valid_git_oid(&oid),"Release-Ergebnis ist kein gültiger Commit");
    ensure!(git(&path,&["merge-base","--is-ancestor",&job.base,&oid]).is_ok(),
        "Release-Ergebnis stammt nicht vom festgelegten Release-Ausgangscommit ab");
    // Do not commit generated artifacts, rewrite main, touch the index, or
    // discard unfinished work. Only commits actually produced by the script
    // belong to this return. The base already exists in the Factory.
    let bundle=if oid==job.base {None}
        else {
            // The pinned ref can be bundled directly. Do not copy the entire
            // repository/history into a temporary bare clone for a version bump.
            let directory=tempfile::tempdir()?;
            let bundle=directory.path().join("release.bundle");
            git_bulk(&path,&["bundle","create",git_path(&bundle)?.as_ref(),
                &format!("refs/factory/release-results/{}",job.release),&format!("^{}",job.base)])?;
            Some((directory,bundle))
        };
    Ok(Captured {oid,bundle})
}

async fn return_one(client: &FactoryClient, runner: RunnerId, registration: RegistrationId,
    root: &Path, job: &ReturnJob) -> Result<()> {
    let work=job.clone();
    let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
    let root=root.to_path_buf();
    let captured=crate::lifecycle::spawn_blocking(move ||capture(&root,&work)).await??;
    let mut input=ReturnCommit {oid:captured.oid,tags_returned:false};
    let result=client.return_release(runner,registration,job.release,&input,
        captured.bundle.as_ref().map(|(_,bundle)|bundle.as_path())).await?;
    ensure!(result.release==job.release && result.oid==input.oid,
        "Factory-Quittung gehört nicht zum eingereichten Release-Ergebnis");
    match result.integration {
        Some(item)=>ensure!(item.oid==input.oid && item.source==format!("release/{}",job.release),
            "Factory-Integration gehört nicht zum Release-Ergebnis"),
        None=>ensure!(input.oid==job.base,"Factory hat die Integration des geänderten Release-Ergebnisses nicht angenommen"),
    }
    if path.exists() {
        let work=job.clone();
        let directory=path.clone();
        let result=input.oid.clone();
        let selected=crate::lifecycle::spawn_blocking(move || {
            // Failed scripts may have created partial version tags. Only a
            // separately pinned completed result authorizes their return.
            if work.status==Status::Failed && recorded_result(&directory,&work)?.is_none() {
                return Ok(factory_platform::git_tags::Tags::new());
            }
            factory_platform::git_tags::release_tags(&directory,&work.base,&result,git_bulk)
        }).await??;
        ensure!(client.return_git_tags(job.project,runner,registration,&path,selected,git_bulk).await?
            ==factory_protocol::project_sync::TagSync::Complete,
            "Factory-Server unterstützt die Tag-Rückführung noch nicht; Main-Ergebnis bleibt bereits eingereicht");
    }
    input.tags_returned=true;
    client.return_release(runner,registration,job.release,&input,None).await?;
    Ok(())
}

pub(super) async fn maintain(client: &FactoryClient, runner: RunnerId, registration: RegistrationId, root: &Path) {
    loop {
        match client.pending_release_returns(runner,registration).await {
            Ok(jobs)=>{
                for job in jobs {
                    if let Err(error)=return_one(client,runner,registration,root,&job).await {
                        eprintln!("Release {}: Rückführung wird automatisch erneut versucht: {error:#}",job.release);
                        let input=ReturnFailure {error:format!("{error:#}")};
                        if let Err(report)=client.release_return_failure(runner,registration,job.release,&input).await {
                            eprintln!("Release {}: Rückführungsfehler konnte nicht gemeldet werden: {report}",job.release);
                        }
                    }
                }
            }
            Err(ClientError::Http {status,..}) if status.as_u16()==404=>{
                // Rolling upgrade: the old Factory has no return protocol yet.
                // Deployment/validation/Engineer lanes remain independent.
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
            Err(error)=>eprintln!("Release-Rückführung: Factory-Abfrage wird erneut versucht: {error}"),
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir,PathBuf,ReturnJob) {
        let directory=tempfile::tempdir().unwrap();
        let root=directory.path().canonicalize().unwrap();
        let mut job=ReturnJob {release:RequestId::new(),project:ProjectId::new(),base:String::new(),status:Status::Succeeded};
        let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
        std::fs::create_dir_all(&path).unwrap();
        git(&path,&["init","-b","main"]).unwrap();
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.110\"\n").unwrap();
        job.base=commit(&path,"release input");
        (directory,root,job)
    }

    fn commit(path: &Path, message: &str) -> String {
        git(path,&["add","--all"]).unwrap();
        git(path,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "-c","commit.gpgsign=false","commit","-m",message]).unwrap();
        git(path,&["rev-parse","HEAD"]).unwrap()
    }

    #[test]
    fn unchanged_release_needs_no_bundle_and_does_not_create_commits() {
        let (_directory,root,job)=fixture();
        let result=capture(&root,&job).unwrap();
        assert_eq!(result.oid,job.base);
        assert!(result.bundle.is_none(),"Unchanged releases need only an immutable receipt, no history upload");
    }

    #[test]
    fn release_versions_return_after_restart_without_touching_unfinished_work() {
        let (_directory,root,job)=fixture();
        let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.111\"\n").unwrap();
        let released=commit(&path,"Release v0.2.111");
        git(&path,&["tag","v0.2.111"]).unwrap();
        std::fs::write(path.join("Cargo.toml"),"unfinished staged edit\n").unwrap();
        git(&path,&["add","Cargo.toml"]).unwrap();
        std::fs::write(path.join("Cargo.toml"),"unfinished working edit\n").unwrap();
        std::fs::write(path.join("artifact"),"keep untracked artifact\n").unwrap();
        let staged=git(&path,&["diff","--cached"]).unwrap();
        for _ in 0..2 {
            let result=capture(&root,&job).unwrap();
            assert_eq!(result.oid,released);
            let (_temp,bundle)=result.bundle.unwrap();
            let destination=tempfile::tempdir().unwrap();
            let destination=destination.path().canonicalize().unwrap();
            crate::project_sync::init(&destination,&job.base).unwrap();
            crate::project_sync::fetch(&destination,&path,&job.base).unwrap();
            git(&destination,&["bundle","unbundle",git_path(&bundle).unwrap().as_ref()]).unwrap();
            assert_eq!(git(&destination,&["show",&format!("{released}:Cargo.toml")]).unwrap(),"version = \"0.2.111\"");
            assert_eq!(git(&path,&["rev-parse","HEAD"]).unwrap(),released);
            assert_eq!(git(&path,&["diff","--cached"]).unwrap(),staged);
            assert_eq!(std::fs::read(path.join("Cargo.toml")).unwrap(),b"unfinished working edit\n");
            assert_eq!(std::fs::read(path.join("artifact")).unwrap(),b"keep untracked artifact\n");
        }
    }

    #[test]
    fn missing_release_directory_is_a_concrete_error_and_never_reruns_or_recreates_it() {
        let root=tempfile::tempdir().unwrap();
        let job=ReturnJob {release:RequestId::new(),project:ProjectId::new(),base:"a".repeat(40),status:Status::Succeeded};
        let error=capture(&root.path().canonicalize().unwrap(),&job).err().unwrap().to_string();
        assert!(error.contains("Release-Checkout fehlt"));
        assert!(!root.path().join(".project-releases").exists());
    }

    #[test]
    fn pinned_release_result_survives_lost_receipts_and_later_checkout_commits() {
        let (_directory,root,job)=fixture();
        let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.111\"\n").unwrap();
        let released=commit(&path,"Release v0.2.111");
        assert_eq!(pin_result(&path,&job).unwrap(),released);
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.112\"\n").unwrap();
        let later=commit(&path,"Later work, not the released result");
        for _ in 0..2 {
            assert_eq!(capture(&root,&job).unwrap().oid,released);
            assert_eq!(git(&path,&["rev-parse","HEAD"]).unwrap(),later);
        }
    }

    #[test]
    fn unrelated_release_history_cannot_be_submitted_or_pinned() {
        let (_directory,root,mut job)=fixture();
        job.base="f".repeat(40);
        assert!(capture(&root,&job).is_err());
        let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
        assert!(crate::project_sync::tip(&path,&format!("refs/factory/release-results/{}",job.release)).is_none());
    }

    #[test]
    fn factory_restart_recovers_a_completed_script_without_promoting_failed_partial_work() {
        for completed in [false,true] {
            let (_directory,root,mut job)=fixture();
            let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
            std::fs::write(path.join("Cargo.toml"),"version = \"0.2.111\"\n").unwrap();
            let generated=commit(&path,"Generated version commit");
            if completed {pin_result(&path,&job).unwrap();}
            job.status=Status::Failed; // execution lease expired during Factory restart
            let returned=capture(&root,&job).unwrap();
            assert_eq!(returned.oid,if completed {generated.clone()} else {job.base.clone()});
            assert_eq!(returned.bundle.is_some(),completed);
            assert_eq!(git(&path,&["rev-parse","HEAD"]).unwrap(),generated);
            assert_eq!(recorded_result(&path,&job).unwrap().is_some(),completed);
        }
    }

    #[tokio::test(flavor="multi_thread")]
    async fn lost_return_response_retries_the_pinned_version_with_the_same_integration_receipt() {
        use axum::{body::{Body,to_bytes},extract::Query,http::{HeaderMap,StatusCode},response::IntoResponse,routing::{get,put},Json,Router};
        use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};
        let (_directory,root,job)=fixture();
        let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
        git(&path,&["tag","inherited"]).unwrap();
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.111\"\n").unwrap();
        let released=commit(&path,"Release v0.2.111");
        let attempts=Arc::new(AtomicUsize::new(0));
        let registration=RegistrationId::new();
        let runner=RunnerId::new();
        let route=format!("/v1/runners/{runner}/releases/{}/return",job.release);
        let tag_route=format!("/v1/runners/{runner}/sync/{}/git-tags",job.project);
        let tag_head=job.base.clone();
        let router=Router::new().route(&route,put({
            let attempts=attempts.clone();
            let expected=released.clone();
            let source=format!("release/{}",job.release);
            move |Query(input):Query<ReturnCommit>,headers:HeaderMap,body:Body| {
                let attempts=attempts.clone();let expected=expected.clone();let source=source.clone();
                async move {
                    assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
                    assert_eq!(input.oid,expected);
                    assert_eq!(to_bytes(body,1024*1024).await.unwrap().is_empty(),input.tags_returned,
                        "Tag receipt reuses the accepted version, without uploading its history again");
                    // The receipt was accepted, but its first response was lost.
                    if attempts.fetch_add(1,Ordering::SeqCst)==0 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                    Json(serde_json::json!({"release":source.strip_prefix("release/").unwrap(),"oid":expected,
                        "integration":{"sequence":42,"source":source,"command":null,"oid":expected,
                            "status":"queued","base":null,"resolution":null,"result":null}})).into_response()
                }
            }
        })).route(&tag_route,get(move || {
            let head=tag_head.clone();
            async move {Json(serde_json::json!({"head":head,"tags":{
                "refs/tags/inherited":"f".repeat(40),
                "refs/tags/partial":"e".repeat(40),
            }}))}
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),"release-return-test-token-at-least-32").unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap();});
        assert!(return_one(&client,runner,registration,&root,&job).await.is_err());
        std::fs::write(path.join("Cargo.toml"),"version = \"0.2.112\"\n").unwrap();
        let later=commit(&path,"Later work");
        git(&path,&["tag","partial"]).unwrap();
        let tags_before=factory_platform::git_tags::list(&path,git).unwrap();
        return_one(&client,runner,registration,&root,&job).await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst),3,"One lost response, one replay, one separate tag receipt");
        assert_eq!(git(&path,&["rev-parse","HEAD"]).unwrap(),later);
        assert_eq!(factory_platform::git_tags::list(&path,git).unwrap(),tags_before,
            "A release receipt must neither import conflicting project tags nor return unfinished tags");
        server.abort();
    }

    #[tokio::test(flavor="multi_thread")]
    async fn unchanged_release_returns_only_metadata_without_uploading_history() {
        use axum::{body::{Body,to_bytes},extract::Query,routing::{get,put},Json,Router};
        let (_directory,root,job)=fixture();
        let runner=RunnerId::new();
        let route=format!("/v1/runners/{runner}/releases/{}/return",job.release);
        let tag_route=format!("/v1/runners/{runner}/sync/{}/git-tags",job.project);
        let tag_head=job.base.clone();
        let expected=job.base.clone();
        let source=format!("release/{}",job.release);
        let router=Router::new().route(&route,put(move |Query(input):Query<ReturnCommit>,body:Body| {
            let expected=expected.clone();let source=source.clone();
            async move {
                assert_eq!(input.oid,expected);
                assert!(to_bytes(body,1).await.unwrap().is_empty());
                Json(serde_json::json!({"release":source.strip_prefix("release/").unwrap(),"oid":expected,"integration":null}))
            }
        })).route(&tag_route,get(move || {
            let head=tag_head.clone();
            async move {Json(serde_json::json!({"head":head,"tags":{}}))}
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=FactoryClient::new(&format!("http://{}",listener.local_addr().unwrap()),"release-return-test-token-at-least-32").unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap();});
        return_one(&client,runner,RegistrationId::new(),&root,&job).await.unwrap();
        server.abort();
    }
}
