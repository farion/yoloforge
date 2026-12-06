//! Deterministic destination checkout publication. Divergence is submitted to
//! the existing Factory Merger; this Runner never resolves conflicts itself.
use crate::{project_sync as sync,Args,workspace::git};
use anyhow::{Context,Result,ensure};
use factory_core::*;
use factory_protocol::{client::FactoryClient,project_sync as wire};
use std::{fs::{self,OpenOptions},path::Path};

enum Outcome { Confirmed(String), Offer(String) }

#[derive(Debug)]
struct CheckoutBusy;
impl std::fmt::Display for CheckoutBusy {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
        f.write_str("Die Arbeitskopie wird gerade abgeglichen. Der Zielbranch-Abgleich wird automatisch fortgesetzt.")
    }
}
impl std::error::Error for CheckoutBusy {}

fn failure(work: &wire::MainDelivery,error: anyhow::Error) -> String {
    eprintln!("Target main {} {}: {error:#}",work.project,work.target.path);
    let rendered=format!("{error:#}");
    if rendered.len()<=2048 {rendered} else {
        "Git-Übernahme fehlgeschlagen. Vollständigen Fehler im Ziel-Runner-Log prüfen; lokale Änderungen und laufende Git-Vorgänge zuerst sichern oder abschließen.".into()
    }
}

fn target(work: &wire::MainDelivery, cache: &Path, workspace_root: &Path) -> Result<(fs::File,Outcome)> {
    ensure!(valid_git_oid(&work.factory_head) && valid_git_oid(&work.required),"Ungültige Main-Übernahme");
    git(cache,&["merge-base","--is-ancestor",&work.required,&work.factory_head])
        .context("Das geprüfte Ergebnis fehlt im Factory-Stand; Factory-Konflikt zuerst klären")?;
    let path=sync::local_path(&work.target.path)?;
    ensure!(path==Path::new(&work.target.path),"Ziel-main muss auf den kanonischen Checkout-Pfad zeigen");
    let common=crate::workspace::common_dir(&path)?;
    ensure!(!path.starts_with(workspace_root) && !common.starts_with(workspace_root),
        "Ein privater Runner-Cache ist kein Ziel-main; echte Arbeitskopie registrieren");
    git(&path,&["check-ref-format","--branch",&work.target.branch])?;
    let raw=git(&path,&["rev-parse","--git-path","factory-local-sync.lock"])?;
    let raw=Path::new(&raw);
    let lock=OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(if raw.is_absolute() {raw.to_path_buf()} else {path.join(raw)})?;
    if let Err(error)=fs2::FileExt::try_lock_exclusive(&lock) {
        if error.kind()==std::io::ErrorKind::WouldBlock
            || fs2::lock_contended_error().raw_os_error().is_some_and(|code|error.raw_os_error()==Some(code)) {
            return Err(CheckoutBusy.into());
        }
        return Err(error).context("Die Sperre für den Zielbranch-Abgleich konnte nicht geöffnet werden");
    }
    crate::publication::safe_checkout_filters(&path)?;
    ensure!(git(&path,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty(),
        "Lokale Änderungen zuerst sichern oder committen; Ziel-main wird danach automatisch erneut übernommen");
    for operation in ["MERGE_HEAD","CHERRY_PICK_HEAD","REVERT_HEAD","rebase-merge","rebase-apply"] {
        let marker=git(&path,&["rev-parse","--git-path",operation])?;
        let marker=Path::new(&marker);
        ensure!(!if marker.is_absolute() {marker.exists()} else {path.join(marker).exists()},
            "Laufenden lokalen Git-Vorgang abschließen; vorhandene Änderungen bleiben erhalten");
    }
    let reference=format!("refs/heads/{}",work.target.branch);
    let before=git(&path,&["rev-parse","--verify",&reference])
        .context("Zielbranch fehlt; den konfigurierten Basisbranch im Ziel-Checkout anlegen")?;
    sync::fetch(&path,cache,&work.factory_head)?;
    git(&path,&["merge-base",&before,&work.factory_head])
        .context("Ziel-Checkout gehört nicht zum Factory-Projekt; konfigurierten Pfad korrigieren")?;
    if git(&path,&["symbolic-ref","--quiet","HEAD"]).ok().as_deref()!=Some(reference.as_str()) {
        // Git refuses a branch checked out in another worktree. Never detach,
        // reset, clean or force another checkout to get around that protection.
        git(&path,&["switch","--no-overwrite-ignore","--",&work.target.branch])
            .context("Zielbranch kann nicht ausgecheckt werden; belegenden Worktree oder lokale Dateien prüfen")?;
    }
    crate::publication::unchanged_target(&path,&work.target.branch,&before)?;
    if before!=work.factory_head {
        if git(&path,&["merge-base","--is-ancestor",&before,&work.factory_head]).is_err() {
            return Ok((lock,Outcome::Offer(before)));
        }
        git(&path,&["-c","merge.autoStash=false","-c","submodule.recurse=false",
            "merge","--ff-only","--no-edit","--no-overwrite-ignore",&work.factory_head])?;
    }
    let applied=git(&path,&["rev-parse","HEAD"])?;
    ensure!(applied==work.factory_head,"Ziel-main wurde gleichzeitig geändert; erneute Prüfung folgt");
    crate::publication::unchanged_target(&path,&work.target.branch,&applied)?;
    ensure!(git(&path,&["status","--porcelain=v1","--untracked-files=all"])?.is_empty(),
        "Ziel-main enthält neue lokale Änderungen; keine Abschlussbestätigung gesendet");
    git(&path,&["merge-base","--is-ancestor",&work.required,&applied])?;
    Ok((lock,Outcome::Confirmed(applied)))
}

pub(crate) async fn run(client: &FactoryClient,args: &Args,reg: RegistrationId) -> Result<()> {
    let Some(work)=client.main_delivery(args.id,reg).await? else {return Ok(());};
    ensure!(work.target.runner==args.id,"Main-Übernahme gehört zu einem anderen Runner");
    ensure!(work.lease.is_some(),"Main-Übernahme hat keine gültige Ausführungskennung; Factory aktualisieren");
    let root=args.workspace_root.as_deref().context("Privater Runner-Arbeitsbereich fehlt")?;
    let cache=sync::repo(root,work.project);
    let attempt=async {
        tokio::task::block_in_place(||sync::init(&cache,&work.factory_head))?;
        if tokio::task::block_in_place(||sync::tip(&cache,&work.factory_head).is_none()) {
            let dir=tempfile::tempdir()?;
            let bundle=dir.path().join("main.bundle");
            client.sync_bundle(args.id,reg,work.project,&wire::Download {
                oid:work.factory_head.clone(),from:None,
            },&bundle).await?;
            tokio::task::block_in_place(||sync::import(&cache,&work.factory_head,&bundle))?;
        }
        tokio::task::block_in_place(||target(&work,&cache,root))
    }.await;
    let mut receipt=wire::MainDeliveryReceipt {
        lease:work.lease,
        target_revision:work.target.revision,path:work.target.path.clone(),branch:work.target.branch.clone(),
        required:work.required.clone(),factory_head:work.factory_head.clone(),head:None,
        clean:false,checked_out:false,error:None,wait:None,
    };
    let _lock=match attempt {
        Ok((lock,Outcome::Confirmed(head)))=>{
            receipt.head=Some(head);receipt.clean=true;receipt.checked_out=true;Some(lock)
        },
        Ok((lock,Outcome::Offer(head)))=>{
            let offer:Result<()>=async {
                let (_dir,bundle)=tokio::task::block_in_place(||
                    sync::bundle(Path::new(&work.target.path),&head,Some(&work.factory_head)))?;
                client.submit_integration(&format!("/v1/runners/{}/main-delivery/{}/offer",args.id,work.request),
                    Some(reg),&serde_json::json!({"oid":head,"lease":work.lease}),&bundle).await?;
                Ok(())
            }.await;
            receipt.head=Some(head);
            receipt.error=Some(match offer {
                Ok(())=>{
                    receipt.wait=Some(wire::MainDeliveryWait::FactoryReconciliation);
                    "Der Zielbranch enthält zusätzliche Commits. Der automatische Abgleich läuft; anschließend wird die Übernahme erneut geprüft.".into()
                },
                Err(error)=>failure(&work,error.context("Ziel-main konnte nicht zur Factory-Integration eingereicht werden")),
            });
            Some(lock)
        },
        Err(error)=>{
            if error.downcast_ref::<CheckoutBusy>().is_some() {
                receipt.wait=Some(wire::MainDeliveryWait::CheckoutBusy);
                receipt.error=Some(error.to_string());
            } else {
                receipt.error=Some(failure(&work,error));
            }
            None
        },
    };
    client.main_delivery_receipt(args.id,reg,work.request,&receipt).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::git_path;
    use std::path::PathBuf;

    fn commit(path: &Path,name: &str) -> String {
        fs::write(path.join(name),name).unwrap();
        git(path,&["add","--",name]).unwrap();
        git(path,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "-c","commit.gpgsign=false","commit","-m",name]).unwrap();
        git(path,&["rev-parse","HEAD"]).unwrap()
    }

    fn fixture() -> (tempfile::TempDir,PathBuf,PathBuf,PathBuf,wire::MainDelivery) {
        let temp=tempfile::tempdir().unwrap();
        let root=temp.path().canonicalize().unwrap();
        let source=root.join("factory");
        let checkout=root.join("checkout");
        let private=root.join("runner-private");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&private).unwrap();
        git(&source,&["init","-b","main"]).unwrap();
        commit(&source,"base");
        git(temp.path(),&["clone","--",&git_path(&source).unwrap(),&git_path(&checkout).unwrap()]).unwrap();
        let head=commit(&source,"incoming");
        let job=wire::MainDelivery {
            request:RequestId::new(),lease:Some(RequestId::new()),project:ProjectId::new(),integration:1,
            target:wire::MainTarget {runner:RunnerId::new(),path:checkout.to_str().unwrap().into(),
                branch:"main".into(),revision:1},required:head.clone(),factory_head:head,
        };
        (temp,source,checkout,private,job)
    }

    #[test]
    fn busy_checkout_is_an_automatic_wait_and_never_changes_git() {
        let (_temp,source,checkout,private,job)=fixture();
        let head=git(&checkout,&["rev-parse","HEAD"]).unwrap();
        let raw=git(&checkout,&["rev-parse","--git-path","factory-local-sync.lock"]).unwrap();
        let raw=Path::new(&raw);
        let lock=OpenOptions::new().create(true).truncate(false).read(true).write(true)
            .open(if raw.is_absolute() {raw.to_path_buf()} else {checkout.join(raw)}).unwrap();
        fs2::FileExt::try_lock_exclusive(&lock).unwrap();
        let error=match target(&job,&source,&private) {Err(error)=>error,Ok(_)=>panic!("Lock must be respected")};
        assert!(error.downcast_ref::<CheckoutBusy>().is_some());
        assert_eq!(git(&checkout,&["rev-parse","HEAD"]).unwrap(),head);
        drop(lock);
        assert!(matches!(target(&job,&source,&private).unwrap().1,Outcome::Confirmed(_)));
    }

    #[test]
    fn main_delivery_switches_a_clean_feature_checkout_without_losing_its_commits() {
        let (_temp,source,checkout,private,job)=fixture();
        git(&checkout,&["switch","-c","feature"]).unwrap();
        let feature=commit(&checkout,"keep-feature");
        let (lock,outcome)=target(&job,&source,&private).unwrap();
        assert!(matches!(outcome,Outcome::Confirmed(ref oid) if oid==&job.factory_head));
        assert_eq!(git(&checkout,&["symbolic-ref","HEAD"]).unwrap(),"refs/heads/main");
        assert_eq!(git(&checkout,&["rev-parse","feature"]).unwrap(),feature);
        assert_eq!(git(&checkout,&["rev-parse","main"]).unwrap(),job.factory_head);
        drop(lock);
        assert!(matches!(target(&job,&source,&private).unwrap().1,Outcome::Confirmed(_)),
            "A lost receipt must be recoverable without another merge");
    }

    #[test]
    fn main_delivery_never_resets_a_divergent_main_and_offers_it_to_the_factory_merger() {
        let (_temp,source,checkout,private,mut job)=fixture();
        let local=commit(&checkout,"keep-main");
        let (lock,outcome)=target(&job,&source,&private).unwrap();
        assert!(matches!(outcome,Outcome::Offer(ref oid) if oid==&local));
        assert_eq!(git(&checkout,&["rev-parse","HEAD"]).unwrap(),local);
        assert_eq!(fs::read_to_string(checkout.join("keep-main")).unwrap(),"keep-main");
        assert!(!checkout.join("incoming").exists());
        drop(lock);
        // A Factory-side merge contains both inputs. Only then may the
        // destination fast-forward and produce an accepted completion receipt.
        sync::fetch(&source,&checkout,&local).unwrap();
        git(&source,&["-c","user.name=Test","-c","user.email=test@example.invalid",
            "-c","commit.gpgsign=false","merge","--no-ff","--no-edit",&local]).unwrap();
        job.factory_head=git(&source,&["rev-parse","HEAD"]).unwrap();
        let (_,outcome)=target(&job,&source,&private).unwrap();
        let Outcome::Confirmed(head)=outcome else {panic!("Factory merge must now apply");};
        let receipt=wire::MainDeliveryReceipt {wait:None,lease:job.lease,target_revision:job.target.revision,path:job.target.path.clone(),
            branch:job.target.branch.clone(),required:job.required.clone(),factory_head:job.factory_head.clone(),
            head:Some(head),clean:true,checked_out:true,error:None};
        assert!(job.accepts(job.target.runner,&receipt));
        git(&checkout,&["merge-base","--is-ancestor",&local,"main"]).unwrap();
        git(&checkout,&["merge-base","--is-ancestor",&job.required,"main"]).unwrap();
    }

    #[test]
    fn main_delivery_preserves_dirty_indexes_and_does_not_switch_them() {
        let (_temp,source,checkout,private,job)=fixture();
        git(&checkout,&["switch","-c","feature"]).unwrap();
        fs::write(checkout.join("base"),"staged").unwrap();
        git(&checkout,&["add","base"]).unwrap();
        fs::write(checkout.join("base"),"unstaged").unwrap();
        let index=git(&checkout,&["write-tree"]).unwrap();
        assert!(target(&job,&source,&private).is_err());
        assert_eq!(git(&checkout,&["symbolic-ref","HEAD"]).unwrap(),"refs/heads/feature");
        assert_eq!(git(&checkout,&["write-tree"]).unwrap(),index);
        assert_eq!(fs::read_to_string(checkout.join("base")).unwrap(),"unstaged");
    }

    #[test]
    fn main_delivery_does_not_steal_main_from_another_worktree() {
        let (temp,source,checkout,private,job)=fixture();
        git(&checkout,&["switch","-c","feature"]).unwrap();
        let other=temp.path().join("occupied-main");
        git(&checkout,&["worktree","add",&git_path(&other).unwrap(),"main"]).unwrap();
        let before=git(&other,&["rev-parse","HEAD"]).unwrap();
        assert!(target(&job,&source,&private).is_err());
        assert_eq!(git(&other,&["rev-parse","HEAD"]).unwrap(),before);
        assert_eq!(git(&checkout,&["symbolic-ref","HEAD"]).unwrap(),"refs/heads/feature");
    }

    #[test]
    fn cache_head_without_the_reviewed_result_cannot_advance_main() {
        let (_temp,source,checkout,private,mut job)=fixture();
        let before=git(&checkout,&["rev-parse","HEAD"]).unwrap();
        job.required="f".repeat(40);
        assert!(target(&job,&source,&private).is_err());
        assert_eq!(git(&checkout,&["rev-parse","HEAD"]).unwrap(),before);
    }

    #[test]
    fn main_delivery_rejects_an_unrelated_checkout_before_switching_or_merging() {
        let (temp,source,_checkout,private,mut job)=fixture();
        let foreign=temp.path().join("unrelated");
        fs::create_dir(&foreign).unwrap();
        git(&foreign,&["init","-b","feature"]).unwrap();
        let original=commit(&foreign,"different-root");
        git(&foreign,&["branch","main"]).unwrap();
        job.target.path=foreign.canonicalize().unwrap().to_str().unwrap().into();
        assert!(target(&job,&source,&private).is_err());
        assert_eq!(git(&foreign,&["symbolic-ref","HEAD"]).unwrap(),"refs/heads/feature");
        assert_eq!(git(&foreign,&["rev-parse","main"]).unwrap(),original);
    }
}
