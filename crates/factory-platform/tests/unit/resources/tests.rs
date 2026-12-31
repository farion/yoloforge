use super::*;

#[test]
fn diagnostic_memory_sampling_reads_only_this_process() {
    let (resident, _) = current_process_memory().expect("current process resource sample");
    assert!(resident > 0);
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn diagnostic_thread_cpu_clock_is_available_and_monotonic() {
    let before = thread_cpu_time().expect("current thread CPU time");
    let after = thread_cpu_time().expect("current thread CPU time");
    assert!(after >= before);
}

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
    let parents = [
        (pid(4), Some(pid(3))),
        (pid(3), Some(pid(2))),
        (pid(9), None),
        (pid(2), Some(pid(1))),
        (pid(1), None),
    ];
    assert_eq!(
        descendants(pid(2), &parents),
        BTreeSet::from([pid(2), pid(3), pid(4)])
    );
}

#[test]
fn own_rss_and_tree_rss_are_distinct_values_from_the_same_sample() {
    let root = Pid::from_u32(2);
    let (cpu, total, own) = service_sample(
        root,
        [
            (Pid::from_u32(3), 11.0, 260 * 1024 * 1024),
            (root, 10.0, 98 * 1024 * 1024),
        ],
    );
    assert_eq!(cpu, 21.0);
    assert_eq!(own, Some(98 * 1024 * 1024));
    assert_eq!(total, 358 * 1024 * 1024);
    assert_eq!(
        service_sample(root, [(Pid::from_u32(3), 11.0, 260)]).2,
        None
    );
}
