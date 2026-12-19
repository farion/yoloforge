//! Sample off the async request/heartbeat path; readers only clone cached data.
use factory_core::resources::ResourceUsage;
use std::{collections::BTreeSet, sync::{Mutex, OnceLock}, time::{Duration, SystemTime, UNIX_EPOCH}};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

static LATEST: OnceLock<Mutex<Option<ResourceUsage>>> = OnceLock::new();
static WORKSPACE_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();

pub fn set_workspace_root(path: std::path::PathBuf) {
    let _ = WORKSPACE_ROOT.set(path);
}

fn workspace_error(path: &std::path::Path) -> Option<String> {
    use std::io::Write;
    let probe = || -> std::io::Result<()> {
        if fs2::available_space(path)? < 128 * 1024 * 1024 {
            return Err(std::io::Error::other("Workspace storage full: less than 128 MiB available; waiting for free disk space"));
        }
        let mut file = tempfile::NamedTempFile::new_in(path)?;
        file.write_all(b"workspace health probe")?;
        file.as_file().sync_all()
    };
    probe().err().map(|error| format!("Workspace storage unavailable: {error}"))
}

pub fn latest() -> Option<ResourceUsage> {
    let cache = LATEST.get_or_init(|| {
        let _ = std::thread::Builder::new().name("resource-sampler".into()).spawn(sample);
        Mutex::new(None)
    });
    cache.lock().ok()?.clone().filter(|usage| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        now.saturating_sub(usage.captured_unix_ms) < 30_000
    })
}

fn descendants(root: Pid, parents: &[(Pid, Option<Pid>)]) -> BTreeSet<Pid> {
    let mut selected = BTreeSet::from([root]);
    loop {
        let previous = selected.len();
        for &(pid, parent) in parents {
            if parent.is_some_and(|parent| selected.contains(&parent)) { selected.insert(pid); }
        }
        if selected.len() == previous { return selected; }
    }
}

fn refresh_kind() -> ProcessRefreshKind {
    // sysinfo includes Linux threads even for `nothing()`. Their RSS is the
    // owning process's RSS, so counting tasks would multiply RAM by thread count.
    ProcessRefreshKind::nothing().without_tasks().with_cpu().with_memory()
}

fn service_sample(root: Pid, processes: impl IntoIterator<Item=(Pid,f32,u64)>) -> (f32,u64,Option<u64>) {
    let (mut cpu,mut memory,mut own)=(0.0,0u64,None);
    for (pid,process_cpu,process_memory) in processes {
        cpu+=process_cpu;
        memory=memory.saturating_add(process_memory);
        if pid==root {own=Some(process_memory);}
    }
    (cpu,memory,own)
}

fn sample() {
    // get_or_init installs the cache before this worker writes its first sample.
    let mut system = System::new();
    let mut primed = false;
    loop {
        system.refresh_cpu_usage();
        system.refresh_memory();
        system.refresh_processes_specifics(ProcessesToUpdate::All, true,
            refresh_kind());
        let parents = system.processes().iter().map(|(pid, process)| (*pid, process.parent())).collect::<Vec<_>>();
        let root=Pid::from_u32(std::process::id());
        let selected = descendants(root, &parents);
        let (cpu,memory,own_memory)=service_sample(root,selected.into_iter().filter_map(|pid|
            system.process(pid).map(|process|(pid,process.cpu_usage(),process.memory()))));
        let usage = ResourceUsage {
            workspace_error: WORKSPACE_ROOT.get().and_then(|path| workspace_error(path)),
            captured_unix_ms: SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            host_cpu_percent: primed.then(|| system.global_cpu_usage()),
            host_memory_used_bytes: system.used_memory(),
            host_memory_total_bytes: system.total_memory(),
            logical_cpus: std::thread::available_parallelism().ok().and_then(|n| n.get().try_into().ok()),
            process_cpu_percent: primed.then_some(cpu),
            process_memory_bytes: memory,
            own_process_memory_bytes: own_memory,
        };
        if usage.valid() {
            if let Some(cache) = LATEST.get() {
                if let Ok(mut cache) = cache.lock() { *cache = Some(usage); }
            }
        }
        primed = true;
        std::thread::sleep(Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_health_probes_writes_and_reports_missing_storage_without_leaving_files() {
        let directory = tempfile::tempdir().unwrap();
        assert_eq!(workspace_error(directory.path()), None);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        let error = workspace_error(&directory.path().join("missing")).unwrap();
        assert!(error.starts_with("Workspace storage unavailable:"));
        assert!(!directory.path().join("missing").exists());
    }

    #[test]
    fn telemetry_does_not_count_threads_as_independent_processes() {
        assert!(!refresh_kind().tasks());
        let mut system = System::new();
        let current = Pid::from_u32(std::process::id());
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[current]), true, refresh_kind());
        assert_eq!(system.processes().len(), 1);
        assert!(system.process(current).unwrap().memory() > 0);
    }

    #[test]
    fn sums_only_the_service_tree_regardless_of_process_order() {
        let pid = Pid::from_u32;
        let parents = [(pid(4), Some(pid(3))), (pid(3), Some(pid(2))),
            (pid(9), None), (pid(2), Some(pid(1))), (pid(1), None)];
        assert_eq!(descendants(pid(2), &parents), BTreeSet::from([pid(2), pid(3), pid(4)]));
    }

    #[test]
    fn own_rss_and_tree_rss_are_distinct_values_from_the_same_sample() {
        let root=Pid::from_u32(2);
        let (cpu,total,own)=service_sample(root,[
            (Pid::from_u32(3),11.0,260*1024*1024),
            (root,10.0,98*1024*1024),
        ]);
        assert_eq!(cpu,21.0);
        assert_eq!(own,Some(98*1024*1024));
        assert_eq!(total,358*1024*1024);
        assert_eq!(service_sample(root,[(Pid::from_u32(3),11.0,260)]).2,None);
    }
}
