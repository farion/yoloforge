//! Background Git synchronization only; no view or status request calls Git here.
use super::*;
use factory_platform::git_tags::{self as tags, Tags};
use std::{fs,path::PathBuf};

fn git(repo: &Path, args: &[&str]) -> anyhow::Result<String> {
    super::project_sync::checked(repo,args).map_err(|error|anyhow::anyhow!("{error:?}"))
}
fn failure(error: anyhow::Error) -> StoreError {
    StoreError::ValueInput(format!("Git-Tag-Abgleich: {error:#}"))
}

impl Store {
    fn tag_repo(&self, project: ProjectId) -> Result<(PathBuf,String)> {
        let state=self.local_sync_state(project)?;
        let head=state.head.ok_or(StoreError::WorkConflict)?;
        Ok((self.sync_repo(project,&head)?,head))
    }

    pub(crate) fn git_tags(&self, project: ProjectId) -> Result<Tags> {
        let (repo,_)=self.tag_repo(project)?;
        tags::list(&repo,git).map_err(failure)
    }

    pub(crate) fn git_tag_bundle(&self, project: ProjectId, selected: Tags)
        -> Result<(tempfile::TempDir,fs::File,u64)> {
        if selected.is_empty() || selected.len()>10_000 {
            return Err(StoreError::Invalid("Ungültige Tag-Auswahl"));
        }
        let (repo,_)=self.tag_repo(project)?;
        let (directory,path)=tags::bundle(&repo,&selected,git).map_err(failure)?;
        let file=fs::File::open(path).map_err(|_|StoreError::Internal)?;
        let len=file.metadata().map_err(|_|StoreError::Internal)?.len();
        Ok((directory,file,len))
    }

    pub(crate) fn import_git_tags(&self, project: ProjectId, bundle: &Path) -> Result<Tags> {
        let (repo,head)=self.tag_repo(project)?;
        let incoming=tags::ingest(&repo,bundle,None,git).map_err(failure)?;
        if incoming.len()>10_000 {return Err(StoreError::Invalid("Zu viele Tags im Bundle"));}
        for name in incoming.keys() {
            // A tag may name a reviewed integration or release result that main
            // has not yet integrated. It must still belong to this project.
            let oid=&incoming[name];
            let commit=git(&repo,&["rev-parse","--verify",&format!("{oid}^{{commit}}")]).map_err(failure)?;
            git(&repo,&["merge-base",&head,&commit]).map_err(|_|
                StoreError::Invalid("Git-Tag gehört nicht zur Factory-Projekthistorie"))?;
        }
        // Git is the only tag store. The ordinary project event wakes Runner
        // and desktop background workers even when main did not change.
        tags::publish(&repo,&incoming,git).map_err(failure)?;
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::sync_targets::changed(&db,project)?;
        db.commit()?;
        tags::list(&repo,git).map_err(failure)
    }
}
