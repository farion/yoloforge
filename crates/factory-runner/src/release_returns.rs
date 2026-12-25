//! Return committed release-script results independently of deployment and its
//! execution lease. The Factory supplies durable pending jobs after reconnects,
//! upgrades and lost upload responses; a release script is never replayed here.
use super::*;
use factory_protocol::client::ClientError;

struct Captured {
    oid: String,
    repository: Option<PathBuf>,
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
        return Ok(Captured {oid:job.base.clone(),repository:None});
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
    let repository=(oid!=job.base).then_some(path);
    Ok(Captured {oid,repository})
}

async fn return_one(client: &FactoryClient, runner: RunnerId, registration: RegistrationId,
    root: &Path, job: &ReturnJob) -> Result<()> {
    let work=job.clone();
    let path=root.join(".project-releases").join(job.project.to_string()).join(job.release.to_string());
    let root=root.to_path_buf();
    let captured=crate::lifecycle::spawn_blocking(move ||capture(&root,&work)).await??;
    if let Some(repository)=&captured.repository {
        client.push_git_objects(job.project,Some((runner,registration)),repository,std::slice::from_ref(&captured.oid)).await?;
    }
    let mut input=ReturnCommit {oid:captured.oid,tags_returned:false};
    let result=client.return_release(runner,registration,job.release,&input).await?;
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
    client.return_release(runner,registration,job.release,&input).await?;
    Ok(())
}

pub(super) async fn maintain(client: &FactoryClient, runner: RunnerId, registration: RegistrationId, root: &Path) {
    let client=client.waiting_for_work(20);
    loop {
        let mut retry=false;
        match client.pending_release_returns(runner,registration).await {
            Ok(jobs)=>{
                for job in jobs {
                    if let Err(error)=return_one(&client,runner,registration,root,&job).await {
                        eprintln!("Release {}: Rückführung wird automatisch erneut versucht: {error:#}",job.release);
                        let input=ReturnFailure {error:format!("{error:#}")};
                        if let Err(report)=client.release_return_failure(runner,registration,job.release,&input).await {
                            eprintln!("Release {}: Rückführungsfehler konnte nicht gemeldet werden: {report}",job.release);
                            retry=true;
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
            Err(error)=>{
                eprintln!("Release-Rückführung: Factory-Abfrage wird erneut versucht: {error}");
                retry=true;
            },
        }
        if retry {tokio::time::sleep(Duration::from_secs(3)).await;}
    }
}

#[cfg(test)]
#[path = "../tests/unit/release_returns/tests.rs"]
mod tests;
