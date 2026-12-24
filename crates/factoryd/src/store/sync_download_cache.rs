//! Rebuildable immutable Git exports. Concurrent consumers share one producer
//! and reopen independent file handles; a failed producer remains retryable.
use super::*;
use std::{collections::BTreeMap, fs::File, path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock}};

type Key = (PathBuf, String, Option<String>);
type Download = (Arc<tempfile::TempDir>, File, u64);
type Entry = OnceLock<Result<Arc<Artifact>>>;
const CAPACITY: usize = 8;
const BYTE_BUDGET: u64 = 512 * 1024 * 1024;

struct Artifact {
    directory: Arc<tempfile::TempDir>,
    bytes: u64,
}

#[derive(Default)]
struct Entries {
    clock: u64,
    items: BTreeMap<Key, (u64, Arc<Entry>)>,
}

#[derive(Default)]
pub(super) struct Cache {
    entries: Mutex<Entries>,
    // Exporting unrelated revisions must not multiply pack-objects memory/IO.
    producer: Mutex<()>,
}

impl Cache {
    pub(super) fn get(&self, repo:&Path, oid:&str, from:Option<&str>,
        build:impl FnOnce()->Result<(tempfile::TempDir, File, u64)>)->Result<Download> {
        let key=(repo.to_owned(),oid.to_owned(),from.map(str::to_owned));
        let entry={
            let mut entries=self.entries.lock().map_err(|_|StoreError::Internal)?;
            entries.clock=entries.clock.wrapping_add(1);
            let clock=entries.clock;
            let item=entries.items.entry(key.clone()).or_insert_with(||(clock,Arc::new(Entry::new())));
            item.0=clock;
            item.1.clone()
        };
        let result=entry.get_or_init(|| {
            let _producer=self.producer.lock().map_err(|_|StoreError::Internal)?;
            let (directory,file,bytes)=build()?;
            drop(file);
            Ok(Arc::new(Artifact {directory:Arc::new(directory),bytes}))
        }).clone();
        {
            let mut entries=self.entries.lock().map_err(|_|StoreError::Internal)?;
            if result.is_err() && entries.items.get(&key).is_some_and(|(_,current)|Arc::ptr_eq(current,&entry)) {
                entries.items.remove(&key);
            }
            // Never evict a running producer. Consumers keep their artifact
            // alive after eviction, including while its HTTP stream is open.
            loop {
                let ready=entries.items.iter().filter_map(|(key,(age,entry))|
                    entry.get().and_then(|value|value.as_ref().ok()).map(|value|(key,*age,value.bytes)))
                    .collect::<Vec<_>>();
                let bytes=ready.iter().fold(0u64,|sum,(_,_,bytes)|sum.saturating_add(*bytes));
                if ready.len()<=1 || ready.len()<=CAPACITY && bytes<=BYTE_BUDGET {break;}
                // The artifacts are files, not retained byte buffers. A global
                // soft byte target must not evict each project's current export:
                // several 200–300 MiB projects otherwise evict one another on
                // every idle sync and continuously repack the same history.
                // Prefer an older export of that same repository. The hard
                // entry bound still applies across repositories, and live HTTP
                // streams retain their own file/directory after eviction.
                let oldest=ready.iter().filter(|(key,age,_)|
                    ready.len()>CAPACITY || ready.iter().any(|(other,newer,_)|
                        other.0==key.0 && newer>age))
                    .min_by_key(|(_,age,_)|*age).map(|(key,_,_)|(*key).clone());
                let Some(oldest)=oldest else {break;};
                entries.items.remove(&oldest);
            }
        }
        let artifact=result?;
        let file=File::open(artifact.directory.path().join("base.bundle")).map_err(|_|StoreError::Internal)?;
        Ok((artifact.directory.clone(),file,artifact.bytes))
    }
}

pub(super) fn get(repo:&Path,oid:&str,from:Option<&str>,
    build:impl FnOnce()->Result<(tempfile::TempDir,File,u64)>)->Result<Download> {
    static CACHE:OnceLock<Cache>=OnceLock::new();
    CACHE.get_or_init(Cache::default).get(repo,oid,from,build)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read,sync::atomic::{AtomicUsize,Ordering}};

    fn artifact()->Result<(tempfile::TempDir,File,u64)> {
        let directory=tempfile::tempdir().map_err(|_|StoreError::Internal)?;
        let path=directory.path().join("base.bundle");
        std::fs::write(&path,b"immutable").map_err(|_|StoreError::Internal)?;
        let file=File::open(path).map_err(|_|StoreError::Internal)?;
        Ok((directory,file,9))
    }

    #[test]
    fn stateless_concurrent_sync_downloads_share_one_export_and_independent_streams() {
        let cache=Cache::default();
        let builds=AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let threads=(0..12).map(|_|scope.spawn(|| {
                let (_,mut file,len)=cache.get(Path::new("/repo"),"head",Some("base"),|| {
                    builds.fetch_add(1,Ordering::SeqCst);
                    artifact()
                }).unwrap();
                let mut bytes=Vec::new();
                file.read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes,b"immutable");
                assert_eq!(len,9);
            })).collect::<Vec<_>>();
            for thread in threads {thread.join().unwrap();}
        });
        assert_eq!(builds.load(Ordering::SeqCst),1);
    }

    #[test]
    fn stateless_failed_sync_export_retries_and_keys_keep_revisions_and_repositories_separate() {
        let cache=Cache::default();
        assert!(cache.get(Path::new("/repo"),"head",None,||Err(StoreError::WorkConflict)).is_err());
        let mut builds=0;
        for (repo,head,base) in [("/repo","head",None),("/repo","other",None),
            ("/repo","head",Some("base")),("/other","head",None)] {
            cache.get(Path::new(repo),head,base,|| {builds+=1;artifact()}).unwrap();
        }
        assert_eq!(builds,4);
    }

    #[test]
    fn stateless_unrelated_exports_cannot_multiply_pack_memory_and_io() {
        let cache=Cache::default();
        let active=AtomicUsize::new(0);
        let peak=AtomicUsize::new(0);
        let start=std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let threads=(0..4).map(|key| {
                let (cache,active,peak,start)=(&cache,&active,&peak,&start);
                scope.spawn(move || {
                    start.wait();
                    cache.get(Path::new("/repo"),&key.to_string(),None,|| {
                        let running=active.fetch_add(1,Ordering::SeqCst)+1;
                        peak.fetch_max(running,Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        let result=artifact();
                        active.fetch_sub(1,Ordering::SeqCst);
                        result
                    }).unwrap();
                })
            }).collect::<Vec<_>>();
            for thread in threads {thread.join().unwrap();}
        });
        assert_eq!(peak.load(Ordering::SeqCst),1);
    }

    #[test]
    fn stateless_sync_export_cache_is_bounded_and_eviction_keeps_existing_stream_alive() {
        let cache=Cache::default();
        let (directory,mut file,_)=cache.get(Path::new("/repo"),"first",None,artifact).unwrap();
        for n in 0..CAPACITY+2 {
            cache.get(Path::new("/repo"),&n.to_string(),None,artifact).unwrap();
        }
        assert_eq!(cache.entries.lock().unwrap().items.len(),CAPACITY);
        assert!(directory.path().exists());
        let mut bytes=Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes,b"immutable");
    }

    #[test]
    fn stateless_idle_sync_keeps_one_current_export_per_project_without_repacking() {
        let cache=Cache::default();
        let builds=AtomicUsize::new(0);
        for _ in 0..4 {
            for project in 0..4 {
                let path=PathBuf::from(format!("/project-{project}"));
                cache.get(&path,"same-head",None,|| {
                    builds.fetch_add(1,Ordering::SeqCst);
                    let (directory,file,_)=artifact()?;
                    // Report realistic export sizes without writing a GiB in a
                    // cache-policy test; no consumer reads beyond the fixture.
                    Ok((directory,file,280*1024*1024))
                }).unwrap();
            }
        }
        assert_eq!(builds.load(Ordering::SeqCst),4,
            "The same idle heads must not be exported again because their combined size exceeds the soft target");
        assert_eq!(cache.entries.lock().unwrap().items.len(),4);
    }

    #[test]
    fn stateless_older_export_of_a_project_is_evicted_before_another_projects_current_base() {
        let cache=Cache::default();
        let large=||{let (directory,file,_)=artifact()?;Ok((directory,file,300*1024*1024))};
        cache.get(Path::new("/a"),"old",None,large).unwrap();
        cache.get(Path::new("/b"),"current",None,large).unwrap();
        cache.get(Path::new("/a"),"new",None,large).unwrap();
        let entries=cache.entries.lock().unwrap();
        assert_eq!(entries.items.len(),2);
        assert!(entries.items.contains_key(&(PathBuf::from("/b"),"current".into(),None)));
        assert!(entries.items.contains_key(&(PathBuf::from("/a"),"new".into(),None)));
    }
}
