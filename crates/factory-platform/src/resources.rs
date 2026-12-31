//! Sample off the async request/heartbeat path; readers only clone cached data.
use factory_core::resources::ResourceUsage;
use std::{
    collections::BTreeSet,
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

static LATEST: OnceLock<Mutex<Option<ResourceUsage>>> = OnceLock::new();
static WORKSPACE_ROOT: OnceLock<std::path::PathBuf> = OnceLock::new();
static CHANGED: OnceLock<tokio::sync::watch::Sender<u64>> = OnceLock::new();

/// Opt-in diagnostics call this on their writer thread, never in a UI frame.
pub fn current_process_memory() -> Option<(u64, u64)> {
    let mut system = System::new();
    let pid = Pid::from_u32(std::process::id());
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().without_tasks().with_memory(),
    );
    system
        .process(pid)
        .map(|process| (process.memory(), process.virtual_memory()))
}

#[cfg(target_os = "windows")]
pub fn thread_cpu_time() -> Option<Duration> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentThread, GetThreadTimes},
    };
    let mut created = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut exited = created;
    let mut kernel = created;
    let mut user = created;
    // SAFETY: the pseudo-handle names the current thread; all output pointers
    // refer to initialized FILETIMEs and remain valid throughout the call.
    if unsafe {
        GetThreadTimes(
            GetCurrentThread(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    let ticks = ticks(kernel).checked_add(ticks(user))?;
    Some(Duration::new(
        ticks / 10_000_000,
        (ticks % 10_000_000) as u32 * 100,
    ))
}

#[cfg(target_os = "linux")]
pub fn thread_cpu_time() -> Option<Duration> {
    let mut time = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime initializes this timespec on success.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, time.as_mut_ptr()) } != 0 {
        return None;
    }
    let time = unsafe { time.assume_init() };
    Some(Duration::new(
        time.tv_sec.try_into().ok()?,
        time.tv_nsec.try_into().ok()?,
    ))
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub fn thread_cpu_time() -> Option<Duration> {
    None
}

pub fn changes() -> tokio::sync::watch::Receiver<u64> {
    CHANGED
        .get_or_init(|| tokio::sync::watch::channel(0).0)
        .subscribe()
}

pub fn set_workspace_root(path: std::path::PathBuf) {
    let _ = WORKSPACE_ROOT.set(path);
}

fn workspace_error(path: &std::path::Path) -> Option<String> {
    use std::io::Write;
    let probe = || -> std::io::Result<()> {
        if fs2::available_space(path)? < 128 * 1024 * 1024 {
            return Err(std::io::Error::other(
                "Workspace storage full: less than 128 MiB available; waiting for free disk space",
            ));
        }
        let mut file = tempfile::NamedTempFile::new_in(path)?;
        file.write_all(b"workspace health probe")?;
        file.as_file().sync_all()
    };
    probe()
        .err()
        .map(|error| format!("Workspace storage unavailable: {error}"))
}

pub fn latest() -> Option<ResourceUsage> {
    let cache = LATEST.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("resource-sampler".into())
            .spawn(sample);
        Mutex::new(None)
    });
    cache.lock().ok()?.clone().filter(|usage| {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        now.saturating_sub(usage.captured_unix_ms) < factory_core::RUNNER_LEASE_MS
    })
}

fn descendants(root: Pid, parents: &[(Pid, Option<Pid>)]) -> BTreeSet<Pid> {
    let mut selected = BTreeSet::from([root]);
    loop {
        let previous = selected.len();
        for &(pid, parent) in parents {
            if parent.is_some_and(|parent| selected.contains(&parent)) {
                selected.insert(pid);
            }
        }
        if selected.len() == previous {
            return selected;
        }
    }
}

fn refresh_kind() -> ProcessRefreshKind {
    // sysinfo includes Linux threads even for `nothing()`. Their RSS is the
    // owning process's RSS, so counting tasks would multiply RAM by thread count.
    ProcessRefreshKind::nothing()
        .without_tasks()
        .with_cpu()
        .with_memory()
}

fn service_sample(
    root: Pid,
    processes: impl IntoIterator<Item = (Pid, f32, u64)>,
) -> (f32, u64, Option<u64>) {
    let (mut cpu, mut memory, mut own) = (0.0, 0u64, None);
    for (pid, process_cpu, process_memory) in processes {
        cpu += process_cpu;
        memory = memory.saturating_add(process_memory);
        if pid == root {
            own = Some(process_memory);
        }
    }
    (cpu, memory, own)
}

fn sample() {
    // get_or_init installs the cache before this worker writes its first sample.
    let mut system = System::new();
    let mut primed = false;
    loop {
        system.refresh_cpu_usage();
        system.refresh_memory();
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        let parents = system
            .processes()
            .iter()
            .map(|(pid, process)| (*pid, process.parent()))
            .collect::<Vec<_>>();
        let root = Pid::from_u32(std::process::id());
        let selected = descendants(root, &parents);
        let (cpu, memory, own_memory) = service_sample(
            root,
            selected.into_iter().filter_map(|pid| {
                system
                    .process(pid)
                    .map(|process| (pid, process.cpu_usage(), process.memory()))
            }),
        );
        let usage = ResourceUsage {
            workspace_error: WORKSPACE_ROOT.get().and_then(|path| workspace_error(path)),
            captured_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            host_cpu_percent: primed.then(|| system.global_cpu_usage()),
            host_memory_used_bytes: system.used_memory(),
            host_memory_total_bytes: system.total_memory(),
            logical_cpus: std::thread::available_parallelism()
                .ok()
                .and_then(|n| n.get().try_into().ok()),
            process_cpu_percent: primed.then_some(cpu),
            process_memory_bytes: memory,
            own_process_memory_bytes: own_memory,
        };
        if usage.valid() {
            if let Some(cache) = LATEST.get() {
                if let Ok(mut cache) = cache.lock() {
                    let changed = cache.as_ref().is_none_or(|old| {
                        (
                            &old.workspace_error,
                            old.logical_cpus,
                            old.host_memory_total_bytes,
                        ) != (
                            &usage.workspace_error,
                            usage.logical_cpus,
                            usage.host_memory_total_bytes,
                        )
                    });
                    *cache = Some(usage);
                    if changed {
                        CHANGED
                            .get_or_init(|| tokio::sync::watch::channel(0).0)
                            .send_modify(|revision| *revision += 1);
                    }
                }
            }
        }
        primed = true;
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(test)]
#[path = "../tests/unit/resources/tests.rs"]
mod tests;
