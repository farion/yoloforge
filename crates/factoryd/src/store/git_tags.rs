//! Background Git synchronization only; no view or status request calls Git here.
use super::*;
use factory_platform::git_tags::{self as tags, Tags};
use std::{fs,path::PathBuf};
use factory_protocol::project_sync::{TagState,TagDownload};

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

    pub(crate) fn git_tags(&self, project: ProjectId) -> Result<TagState> {
        let (repo,head)=self.tag_repo(project)?;
        Ok(TagState {head,tags:tags::list(&repo,git).map_err(failure)?})
    }

    pub(crate) fn git_tag_bundle(&self, project: ProjectId, selected: TagDownload)
        -> Result<(tempfile::TempDir,fs::File,u64)> {
        if selected.tags.is_empty() || selected.tags.len()>10_000 {
            return Err(StoreError::Invalid("Ungültige Tag-Auswahl"));
        }
        let (repo,_)=self.tag_repo(project)?;
        let (directory,path)=tags::bundle(&repo,&selected.tags,selected.from.as_deref(),git).map_err(failure)?;
        let file=fs::File::open(path).map_err(|_|StoreError::Internal)?;
        let len=file.metadata().map_err(|_|StoreError::Internal)?.len();
        Ok((directory,file,len))
    }

    pub(crate) fn import_git_tags(&self, project: ProjectId, bundle: &Path) -> Result<TagState> {
        let (repo,_)=self.tag_repo(project)?;
        let incoming=tags::ingest(&repo,bundle,None,git).map_err(failure)?;
        self.publish_git_tags(project,incoming)?;
        self.git_tags(project)
    }

    /// Publish refs whose objects are already present, returning only tags that
    /// still need an object pack. A lightweight tag at current main sends none.
    pub(crate) fn publish_git_tags(&self, project: ProjectId, incoming: Tags) -> Result<Tags> {
        let (repo,head)=self.tag_repo(project)?;
        if incoming.len()>10_000 {return Err(StoreError::Invalid("Zu viele Tags im Bundle"));}
        // Validate JSON advertisements just like bundle advertisements.
        let advertisement=incoming.iter().map(|(name,oid)|format!("{oid} {name}")).collect::<Vec<_>>().join("\n");
        if tags::parse(&advertisement).map_err(failure)?!=incoming {
            return Err(StoreError::Invalid("Ungültige Tag-Referenzen"));
        }
        tags::additions(&incoming,&tags::list(&repo,git).map_err(failure)?).map_err(failure)?;
        let available=tags::available(&repo,&incoming,git);
        for name in available.keys() {
            // A tag may name a reviewed integration or release result that main
            // has not yet integrated. It must still belong to this project.
            let oid=&available[name];
            let commit=git(&repo,&["rev-parse","--verify",&format!("{oid}^{{commit}}")]).map_err(failure)?;
            git(&repo,&["merge-base",&head,&commit]).map_err(|_|
                StoreError::Invalid("Git-Tag gehört nicht zur Factory-Projekthistorie"))?;
        }
        // Git is the only tag store. The ordinary project event wakes Runner
        // and desktop background workers even when main did not change.
        let missing=tags::additions(&incoming,&available).map_err(failure)?;
        if available.is_empty() {return Ok(missing);}
        tags::publish(&repo,&available,git).map_err(failure)?;
        let mut connection=self.0.get().map_err(|_|StoreError::Internal)?;
        let db=connection.transaction()?;
        super::sync_targets::changed(&db,project)?;
        db.commit()?;
        Ok(missing)
    }
}
